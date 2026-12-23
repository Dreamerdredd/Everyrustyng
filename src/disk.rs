//! Discos: cuáles hay, un hilo por cada uno y soltarlos cuando se quieren expulsar.
//! Cualquier disco local sirve, fijo o extraíble y con cualquier formato: NTFS se lee por la
//! vía rápida (ntfs.rs) y el resto, o NTFS sin permisos de administrador, recorriendo carpetas (walk.rs).

use crate::index::Volume;
use crate::wide::{from_wide, w};
use crate::{ntfs, walk, FAILED, PENDING, UI_HWND, VOLS};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::CancelIoEx;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PostMessageW, RegisterDeviceNotificationW, UnregisterDeviceNotification, DBT_DEVTYP_HANDLE, DEV_BROADCAST_HANDLE,
};

/// Carpetas que no se indexan (ahorra memoria; nadie busca ahí). '*' = cualquier carpeta.
pub const EXCLUDES: &[&str] = &[
    "Windows\\WinSxS",
    "Windows\\servicing",
    "Windows\\SoftwareDistribution",
    "Windows\\Prefetch",
    "Windows\\Logs",
    "Windows\\Installer",
    "Windows\\Temp",
    "Windows\\assembly",
    "Windows\\System32\\DriverStore",
    "Windows\\Microsoft.NET\\assembly",
    "$Recycle.Bin",
    "System Volume Information",
    "$WinREAgent",
    "ProgramData\\Microsoft\\Windows\\WER",
    "ProgramData\\Package Cache",
    "ProgramData\\Microsoft\\Windows\\Containers",
    // Accesos directos del menú Inicio: ya salen como aplicaciones.
    "ProgramData\\Microsoft\\Windows\\Start Menu",
    "Users\\*\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu",
    "Users\\*\\AppData\\Local\\Temp",
    "Users\\*\\AppData\\Local\\Microsoft\\Windows\\INetCache",
    "Users\\*\\AppData\\Local\\Packages\\*\\AC",
    "Users\\*\\AppData\\Local\\Google\\Chrome\\User Data\\*\\Cache",
    "Users\\*\\AppData\\Local\\Google\\Chrome\\User Data\\*\\Code Cache",
    "Users\\*\\AppData\\Local\\Microsoft\\Edge\\User Data\\*\\Cache",
    "Users\\*\\AppData\\Local\\Microsoft\\Edge\\User Data\\*\\Code Cache",
    "Users\\*\\AppData\\Roaming\\discord\\Cache",
    "Users\\*\\AppData\\Roaming\\discord\\Code Cache",
];

pub struct Info {
    pub letter: char,
    pub name: String,
    pub fs: String,
    pub removable: bool,
}

fn letters() -> impl Iterator<Item = char> {
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z').filter(move |&l| mask >> (l as u32 - 'A' as u32) & 1 != 0)
}

/// None si no es un disco local con algo dentro (red, DVD, lector de tarjetas vacío...).
pub fn info(letter: char) -> Option<Info> {
    let root = w(&format!("{letter}:\\"));
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if !matches!(kind, 2 | 3 | 6) {
        return None; // 2 = extraíble, 3 = fijo, 6 = disco en memoria
    }
    let (mut name, mut fs) = ([0u16; 64], [0u16; 32]);
    let ok = unsafe {
        GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), 64, null_mut(), null_mut(), null_mut(), fs.as_mut_ptr(), 32)
    };
    (ok != 0).then(|| Info { letter, name: from_wide(&name), fs: from_wide(&fs), removable: kind == 2 })
}

pub fn list() -> Vec<Info> {
    letters().filter_map(info).collect()
}

struct Task {
    id: u32,
    letter: char,
    handle: isize, // 0 = nada abierto en el disco
    stop: bool,
}
static TASKS: Mutex<Vec<Task>> = Mutex::new(Vec::new());

/// ¿Hay un hilo leyendo o vigilando ese disco?
pub fn active(letter: char) -> bool {
    TASKS.lock().unwrap().iter().any(|t| t.letter == letter && !t.stop)
}

/// Empieza con los discos que falten: al arrancar, al conectar uno o al mirarlos en Configuración.
pub fn scan() {
    for l in letters() {
        if active(l) || crate::skipped(l) || info(l).is_none() {
            continue;
        }
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let id = NEXT.fetch_add(1, Relaxed);
        TASKS.lock().unwrap().push(Task { id, letter: l, handle: 0, stop: false });
        PENDING.fetch_add(1, Relaxed);
        std::thread::spawn(move || run(id, l));
    }
}

/// Quita el disco del índice y suelta lo que tenga abierto en él.
pub fn stop(letter: char) {
    for t in TASKS.lock().unwrap().iter_mut().filter(|t| t.letter == letter) {
        t.stop = true;
        unsafe { CancelIoEx(t.handle as HANDLE, null()) };
    }
    VOLS.write().unwrap().retain(|v| v.letter != letter);
}

/// Windows pregunta si puede expulsar el disco de ese identificador: soltarlo antes de contestar.
pub fn eject(handle: isize) {
    let Some(l) = TASKS.lock().unwrap().iter().find(|t| t.handle == handle && handle != 0).map(|t| t.letter) else { return };
    for _ in 0..150 {
        stop(l); // se repite: el hilo pudo estar justo entre dos lecturas
        if !TASKS.lock().unwrap().iter().any(|t| t.letter == l && t.handle != 0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn stopped(id: u32) -> bool {
    !TASKS.lock().unwrap().iter().any(|t| t.id == id && !t.stop)
}

/// Identificador abierto en un disco, con aviso de expulsión. Se cierra solo.
pub struct Handle {
    pub h: HANDLE,
    id: u32,
    notify: *mut core::ffi::c_void,
}

impl Handle {
    pub fn open(path: &str, access: u32, flags: u32, id: u32) -> Result<Handle, u32> {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let h = unsafe { CreateFileW(w(path).as_ptr(), access, share, null(), OPEN_EXISTING, flags, null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            return Err(unsafe { GetLastError() });
        }
        let mut notify = null_mut();
        if let Some(t) = TASKS.lock().unwrap().iter_mut().find(|t| t.id == id) {
            t.handle = h as isize;
            unsafe {
                let mut f: DEV_BROADCAST_HANDLE = std::mem::zeroed();
                f.dbch_size = std::mem::size_of::<DEV_BROADCAST_HANDLE>() as u32;
                f.dbch_devicetype = DBT_DEVTYP_HANDLE;
                f.dbch_handle = h;
                notify = RegisterDeviceNotificationW(UI_HWND.load(Relaxed) as HANDLE, &f as *const _ as _, 0);
            }
        }
        Ok(Handle { h, id, notify })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            if !self.notify.is_null() {
                UnregisterDeviceNotification(self.notify);
            }
            // Con la lista bloqueada: `stop` no debe tocar un identificador ya cerrado.
            let mut tasks = TASKS.lock().unwrap();
            CloseHandle(self.h);
            if let Some(t) = tasks.iter_mut().find(|t| t.id == self.id) {
                t.handle = 0;
            }
        }
    }
}

pub enum Source {
    Ntfs(ntfs::Source),
    Walk(walk::Source),
}

/// Lee el disco entero por la mejor vía disponible.
pub fn load(id: u32, letter: char) -> Result<(Volume, Source), u32> {
    if info(letter).is_some_and(|i| i.fs == "NTFS") {
        if let Ok((v, s)) = ntfs::load(id, letter) {
            return Ok((v, Source::Ntfs(s)));
        }
    }
    walk::load(id, letter).map(|(v, s)| (v, Source::Walk(s)))
}

/// Hilo por disco: indexa y luego sigue los cambios hasta que se quite o se apague el disco.
fn run(id: u32, letter: char) {
    let mut first = true;
    let mut wait = 5;
    loop {
        let loaded = load(id, letter);
        if first {
            PENDING.fetch_sub(1, Relaxed);
        }
        match loaded {
            Ok((mut v, mut src)) => {
                v.id = id;
                {
                    let mut vols = VOLS.write().unwrap();
                    if stopped(id) {
                        break;
                    }
                    match vols.iter().position(|o| o.id == id) {
                        Some(p) => vols[p] = v,
                        None => vols.push(v),
                    }
                }
                first = false;
                notify_ui();
                match &mut src {
                    Source::Ntfs(s) => s.watch(id),
                    Source::Walk(s) => s.watch(id),
                }
            }
            Err(_) if first => {
                FAILED.fetch_add(1, Relaxed);
                break;
            }
            Err(_) => {}
        }
        if stopped(id) || !letters().any(|l| l == letter) {
            break;
        }
        // Diario borrado, disco formateado o demasiados cambios de golpe: leerlo otra vez,
        // cada vez con más calma si se repite.
        std::thread::sleep(Duration::from_secs(wait));
        wait = (wait * 2).min(300);
    }
    VOLS.write().unwrap().retain(|v| v.id != id);
    TASKS.lock().unwrap().retain(|t| t.id != id);
    notify_ui();
}

pub fn notify_ui() {
    let h = UI_HWND.load(Relaxed);
    if h != 0 {
        unsafe { PostMessageW(h as HWND, crate::ui::WM_APP_INDEX, 0, 0) };
    }
}
