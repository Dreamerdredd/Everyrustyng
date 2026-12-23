//! Ayudante efímero: el mismo exe con `--ayudante`. Aquí vive lo pesado del shell de Windows
//! (iconos, lista de apps, abrir como administrador). Se cierra al quedar la barra en reposo,
//! y con él se va toda la memoria que el shell nunca devuelve. Además, un disco dormido o un
//! icono lento no congelan la barra.

use crate::apps::{self, App};
use crate::dll::{CoInitializeEx, CoTaskMemFree, SHGetFileInfoW, SHParseDisplayName, ShellExecuteW};
use crate::fold::fold;
use crate::ui::WM_APP_ICON;
use crate::wide::w;
use std::io::{BufRead, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::System::Com::COINIT_APARTMENTTHREADED;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_USEFILEATTRIBUTES};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Qué se le pide. El icono es siempre el que trae el programa, la carpeta o el tipo de archivo.
pub const ICON_APP: char = 'A'; // app del menú Inicio
pub const ICON_OWN: char = 'P'; // el del propio archivo o carpeta
pub const ICON_TYPE: char = 'T'; // el de su extensión, sin tocar el disco
pub const RUN_ADMIN: char = 'R';

/// El proceso y si se le ha pedido abrir algo como administrador: entonces no se le corta a medias.
pub struct Helper(Child, bool);

impl Helper {
    pub fn start(hwnd: HWND, want_apps: bool) -> Option<Helper> {
        Command::new(std::env::current_exe().ok()?)
            .args(["--ayudante", &(hwnd as isize).to_string(), if want_apps { "1" } else { "0" }])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .ok()
            .map(|c| Helper(c, false))
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }

    /// false = el ayudante ya no vive.
    pub fn send(&mut self, what: char, id: u32, target: &str) -> bool {
        // NTFS admite saltos de línea en un nombre: colarían otra orden, y aquí hay permisos de administrador.
        if target.chars().any(char::is_control) {
            return true;
        }
        self.1 |= what == RUN_ADMIN;
        self.0.stdin.as_mut().is_some_and(|i| i.write_all(format!("{what}{id}\t{target}\n").as_bytes()).is_ok())
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        if !self.1 {
            let _ = self.0.kill();
        }
    }
}

/// Lista de apps recibida del ayudante: "nombre\tdestino\n"...
pub fn parse_apps(text: &str) -> Vec<App> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(n, t)| App { name: n.into(), folded: fold(n), target: t.into() })
        .collect()
}

static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static MORE: Condvar = Condvar::new();
static LAUNCHING: AtomicBool = AtomicBool::new(false);

/// Punto de entrada del proceso ayudante.
pub fn main(hwnd: isize, want_apps: bool) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _);
    }
    if want_apps {
        std::thread::spawn(move || {
            let text: String = apps::enumerate().iter().filter(|a| !a.name.chars().any(char::is_control)).map(|a| format!("{}\t{}\n", a.name, a.target)).collect();
            let cd = COPYDATASTRUCT { dwData: 1, cbData: text.len() as u32, lpData: text.as_ptr() as _ };
            unsafe { SendMessageW(hwnd as HWND, WM_COPYDATA, 0, &cd as *const _ as isize) };
        });
    }
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if line.starts_with(RUN_ADMIN) {
                LAUNCHING.store(true, Relaxed);
            }
            QUEUE.lock().unwrap().push(line);
            MORE.notify_one();
        }
        while LAUNCHING.load(Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::process::exit(0); // Lince se cerró
    });
    loop {
        // Lo último pedido va primero: es lo que se está viendo.
        let line = MORE.wait_while(QUEUE.lock().unwrap(), |q| q.is_empty()).unwrap().pop().unwrap_or_default();
        let Some((head, target)) = line.split_once('\t') else { continue };
        let Some(what) = head.chars().next() else { continue };
        unsafe {
            if what == RUN_ADMIN {
                ShellExecuteW(null_mut(), w("runas").as_ptr(), w(target).as_ptr(), null(), null(), SW_SHOWNORMAL);
                LAUNCHING.store(false, Relaxed);
                continue;
            }
            let icon = icon_of(what, target);
            // La ventana se queda con una copia; este original se destruye al volver.
            SendMessageW(hwnd as HWND, WM_APP_ICON, icon as usize, head[1..].parse().unwrap_or(0));
            if !icon.is_null() {
                DestroyIcon(icon);
            }
        }
    }
}

unsafe fn icon_of(what: char, target: &str) -> HICON {
    let mut sfi: SHFILEINFOW = std::mem::zeroed();
    let sz = std::mem::size_of::<SHFILEINFOW>() as u32;
    let flags = SHGFI_ICON | SHGFI_LARGEICON;
    let t = w(target);
    let r = match what {
        ICON_APP => {
            let mut pidl = null_mut();
            if SHParseDisplayName(t.as_ptr(), null_mut(), &mut pidl, 0, null_mut()) < 0 {
                return null_mut();
            }
            let r = SHGetFileInfoW(pidl as *const u16, 0, &mut sfi, sz, flags | SHGFI_PIDL);
            CoTaskMemFree(pidl as _);
            r
        }
        ICON_OWN => SHGetFileInfoW(t.as_ptr(), 0, &mut sfi, sz, flags),
        _ => SHGetFileInfoW(t.as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut sfi, sz, flags | SHGFI_USEFILEATTRIBUTES),
    };
    if r == 0 { null_mut() } else { sfi.hIcon }
}

#[cfg(test)]
mod tests {
    #[test]
    fn apps_de_texto() {
        let a = super::parse_apps("Música\tshell:AppsFolder\\x\nrota\nB\ty\n");
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].name.as_str(), a[0].folded.as_slice()), ("Música", &b"musica"[..]));
    }
}
