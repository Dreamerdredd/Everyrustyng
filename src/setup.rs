//! Instalador y desinstalador. Es el mismo exe: con «setup» en el nombre (LinceSetup.exe) instala, y con
//! `--desinstalar` quita. La ventana corre con permisos normales; al pulsar el botón abre otra copia como
//! administrador (`--hacer …`), sin ventana, que hace el trabajo y contesta con su código de salida.

use crate::config::{self, Config};
use crate::dll::*;
use crate::draw::{Canvas, Rc};
use crate::lang::{self, t, tf};
use crate::ui::{face, font, rgb, windows_dir, CLASS, DARK};
use crate::wide::{from_pwstr, w};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows_sys::Win32::System::Com::COINIT_APARTMENTTHREADED;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, REG_DWORD, REG_SZ};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TASK: &str = "\\Lince\\Lince";
/// Ficha en «Aplicaciones instaladas» de Windows.
const ENTRY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Lince";
const VERSION: &str = env!("CARGO_PKG_VERSION");

// Códigos de salida de la copia con permisos.
const OK: u32 = 0;
const NO_COPY: u32 = 1;
const NO_TASK: u32 = 2;
const NO_START: u32 = 3;

// ---------- El trabajo, como administrador ----------

/// `C:\Program Files\Lince`. Se pregunta al sistema: las variables de entorno las puede cambiar cualquiera.
fn dir() -> Option<PathBuf> {
    unsafe {
        let mut p = null_mut();
        let r = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, null_mut(), &mut p);
        let s = from_pwstr(p);
        CoTaskMemFree(p as _);
        (r >= 0 && !s.is_empty()).then(|| Path::new(&s).join("Lince"))
    }
}

fn installed_config(dir: &Path) -> Config {
    Config::parse(&std::fs::read_to_string(dir.join("lince.ini")).unwrap_or_default())
}

/// Repite algo hasta que salga bien: un antivirus o el Lince que se cierra pueden tener el archivo ocupado.
fn retry(mut f: impl FnMut() -> bool) -> bool {
    (0..50).any(|_| f() || { std::thread::sleep(Duration::from_millis(200)); false })
}

fn schtasks(args: &[&str]) -> bool {
    std::process::Command::new(windows_dir() + "\\System32\\schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

/// Tarea que abre Lince al iniciar sesión, con permisos de administrador y prioridad normal (4).
fn task_xml(user: &str, exe: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (user, exe) = (esc(user), esc(exe));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
        <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\
        <Triggers><LogonTrigger><UserId>{user}</UserId></LogonTrigger></Triggers>\
        <Principals><Principal id=\"Author\"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType>\
        <RunLevel>HighestAvailable</RunLevel></Principal></Principals>\
        <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\
        <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\
        <ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>\
        <Actions Context=\"Author\"><Exec><Command>{exe}</Command></Exec></Actions></Task>"
    )
}

unsafe fn close_lince() {
    let h = FindWindowW(w(CLASS).as_ptr(), null());
    let mut pid = 0;
    if h.is_null() || GetWindowThreadProcessId(h, &mut pid) == 0 {
        return;
    }
    let p = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
    if !p.is_null() {
        TerminateProcess(p, 0);
        WaitForSingleObject(p, 10_000);
        CloseHandle(p);
    }
}

fn install(choice: i32, user: &str) -> u32 {
    let (Some(dir), Ok(me)) = (dir(), std::env::current_exe()) else { return NO_COPY };
    let Ok(bytes) = std::fs::read(me) else { return NO_COPY };
    unsafe { close_lince() };
    let exe = dir.join("lince.exe");
    if std::fs::create_dir_all(&dir).is_err() || !retry(|| std::fs::write(&exe, &bytes).is_ok()) {
        return NO_COPY;
    }
    if choice != 0 {
        let mut c = installed_config(&dir);
        c.0[config::LANG] = choice;
        if std::fs::write(dir.join("lince.ini"), c.text()).is_err() {
            return NO_COPY;
        }
    }
    let path = exe.to_string_lossy();
    // En la carpeta protegida: en la de temporales, otro programa podría cambiar la tarea antes de crearla.
    let xml = dir.join("lince-tarea.xml");
    let utf16: Vec<u8> = format!("\u{FEFF}{}", task_xml(user, &path)).encode_utf16().flat_map(u16::to_le_bytes).collect();
    let made = std::fs::write(&xml, utf16).is_ok() && schtasks(&["/Create", "/TN", TASK, "/XML", &xml.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(&xml);
    if !made {
        return NO_TASK;
    }
    let text = |name: &str, v: &str| unsafe {
        let v = w(v);
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, w(ENTRY).as_ptr(), w(name).as_ptr(), REG_SZ, v.as_ptr() as _, v.len() as u32 * 2)
    };
    let number = |name: &str, v: u32| unsafe {
        RegSetKeyValueW(HKEY_LOCAL_MACHINE, w(ENTRY).as_ptr(), w(name).as_ptr(), REG_DWORD, &v as *const _ as _, 4)
    };
    text("DisplayName", "Lince");
    text("DisplayVersion", VERSION);
    text("Publisher", "Everyrusthing");
    text("DisplayIcon", &path);
    text("InstallLocation", &dir.to_string_lossy());
    text("UninstallString", &format!("\"{path}\" --desinstalar"));
    number("EstimatedSize", bytes.len() as u32 / 1024);
    number("NoModify", 1);
    number("NoRepair", 1);
    let up = schtasks(&["/Run", "/TN", TASK]) && retry(|| unsafe { !FindWindowW(w(CLASS).as_ptr(), null()).is_null() });
    if up { OK } else { NO_START }
}

fn remove() -> u32 {
    let Some(dir) = dir() else { return NO_COPY };
    unsafe { close_lince() };
    schtasks(&["/Delete", "/TN", TASK, "/F"]);
    unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, w(ENTRY).as_ptr()) };
    let later = |p: &Path| unsafe { MoveFileExW(w(&p.to_string_lossy()).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    // Solo los archivos de Lince, por si alguien guardó ahí algo suyo.
    for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !(name.starts_with("lince") || name.starts_with("indice-")) || std::fs::remove_file(&f).is_ok() {
            continue;
        }
        // Este mismo programa está en marcha y no se puede borrar: cambia de nombre (para no estorbar si se
        // vuelve a instalar antes de reiniciar) y Windows lo borra en el próximo arranque.
        let old = dir.join(format!("lince-{}.borrar", std::process::id()));
        if std::fs::rename(&f, &old).is_ok() {
            later(&old);
        }
    }
    if std::fs::remove_dir(&dir).is_err() {
        later(&dir);
    }
    if dir.join("lince.exe").exists() { NO_COPY } else { OK }
}

/// `--hacer instalar IDIOMA USUARIO` o `--hacer quitar`.
pub fn work(args: &[String]) -> u32 {
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    match args {
        [what, choice, user] if what == "instalar" => install(choice.parse().unwrap_or(0), user),
        [what] if what == "quitar" => remove(),
        _ => NO_COPY,
    }
}

// ---------- La ventana ----------

const W: i32 = 440;
const H: i32 = 400;
const ORANGE: u32 = rgb(232, 132, 44); // el del icono
const T_WAIT: usize = 1;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Ask,
    Working,
    Done,
    Failed(u32),
}

struct Ui {
    hwnd: HWND,
    remove: bool,
    update: bool,
    shortcut: String,
    choice: i32, // idioma pulsado: 0 = ninguno, se queda el de Windows
    state: State,
    refused: bool, // dijo que no al permiso
    hover: Option<usize>,
    focus: usize,
    keys: bool, // marcar el botón elegido con el teclado
    dpi: i32,
    fonts: [HFONT; 4], // título, texto, botón, iconos
    icon: HICON,
    job: HANDLE,
}
static mut UI: *mut Ui = null_mut();

fn ui() -> &'static mut Ui {
    unsafe { &mut *UI }
}
fn px(v: i32) -> i32 {
    v * ui().dpi / 96
}

const CLOSE: usize = 0;
const SPANISH: usize = 1;
const ENGLISH: usize = 2;
const MAIN: usize = 3;
/// Sitio de cada botón, a 96 ppp.
const BUTTONS: [Rc; 4] = [[W - 48, 8, W - 8, 48], [14, 14, 90, 42], [90, 14, 166, 42], [W / 2 - 105, 328, W / 2 + 105, 368]];

unsafe fn look() {
    let u = ui();
    u.dpi = GetDpiForWindow(u.hwnd) as i32;
    for f in u.fonts.into_iter().filter(|f| !f.is_null()) {
        DeleteObject(f);
    }
    let f = face("Segoe UI Variable Text", "Segoe UI");
    u.fonts = [font(f, px(24), 600), font(f, px(14), 400), font(f, px(15), 600), font(face("Segoe Fluent Icons", "Segoe MDL2 Assets"), px(14), 400)];
    if !u.icon.is_null() {
        DestroyIcon(u.icon);
    }
    u.icon = LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, px(104), px(104), 0) as _;
}

pub fn window(remove: bool) {
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32); // nada de bibliotecas de la carpeta Descargas
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _);
        let dir = dir().unwrap_or_default();
        let cfg = installed_config(&dir);
        lang::set(cfg.0[config::LANG]);
        let hinst = GetModuleHandleW(null());
        let cls = w("LinceInstalador");
        let icon = LoadIconW(hinst, 1 as _);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW, cls.as_ptr(), w("Lince").as_ptr(), WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            0, 0, 10, 10, null_mut(), null_mut(), hinst, null(),
        );
        UI = Box::into_raw(Box::new(Ui {
            hwnd,
            remove,
            update: dir.join("lince.exe").exists(),
            shortcut: config::combo_name(cfg.0[config::SHOW]),
            choice: 0,
            state: State::Ask,
            refused: false,
            hover: None,
            focus: MAIN,
            keys: false,
            dpi: 96,
            fonts: [null_mut(); 4],
            icon: null_mut(),
            job: null_mut(),
        }));
        let round: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(hwnd, 33, &round as *const _ as _, 4);
        look();
        let mut a: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut a as *mut _ as _, 0);
        let (x, y) = ((a.left + a.right - px(W)) / 2, (a.top + a.bottom - px(H)) / 2);
        SetWindowPos(hwnd, null_mut(), x, y, px(W), px(H), SWP_NOZORDER);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Título, explicación y botón de lo que toca ahora.
fn texts(u: &Ui) -> (&'static str, String, &'static str) {
    let close = t("Cerrar", "Close");
    match u.state {
        State::Ask if u.refused => (
            t("Falta tu permiso", "Permission needed"),
            t("Windows no recibió tu permiso, así que no ha cambiado nada. Pulsa el botón y elige «Sí».", "Windows didn’t get your permission, so nothing has changed. Press the button and choose “Yes”.").into(),
            t("Intentar otra vez", "Try again"),
        ),
        State::Ask if u.remove => (
            t("¿Quitar Lince?", "Remove Lince?"),
            t("Se borrarán el programa y sus ajustes. Tus archivos no se tocan.", "This deletes the program and its settings. Your files are not touched.").into(),
            t("Quitar", "Remove"),
        ),
        State::Ask if u.update => (
            "Lince",
            tf!("Actualiza a la versión {}. Tus ajustes se conservan. Windows te pedirá permiso.", "Update to version {}. Your settings are kept. Windows will ask for your permission.", VERSION),
            t("Actualizar", "Update"),
        ),
        State::Ask => (
            "Lince",
            t("Encuentra tus archivos, programas y ajustes en cuanto los escribes. Windows te pedirá permiso para instalarlo.", "Find your files, apps and settings as you type. Windows will ask for your permission to install it.").into(),
            t("Instalar", "Install"),
        ),
        State::Working if u.remove => (t("Quitando Lince…", "Removing Lince…"), t("Tarda unos segundos.", "This takes a few seconds.").into(), ""),
        State::Working => (t("Instalando Lince…", "Installing Lince…"), t("Tarda unos segundos.", "This takes a few seconds.").into(), ""),
        State::Done if u.remove => (
            t("Lince se ha quitado", "Lince has been removed"),
            t("Windows borrará el último archivo la próxima vez que reinicies.", "Windows will delete the last file the next time you restart.").into(),
            close,
        ),
        State::Done => (
            t("Lince está listo", "Lince is ready"),
            tf!("Pulsa {} para buscar. Se abrirá solo cuando inicies Windows.", "Press {} to search. It will open by itself when Windows starts.", u.shortcut),
            close,
        ),
        State::Failed(code) => (
            t("No se pudo terminar", "Couldn’t finish"),
            match code {
                NO_TASK => t("Windows no dejó crear la tarea que abre Lince al iniciar sesión.", "Windows didn’t allow the task that opens Lince when you sign in."),
                NO_START => t("Lince se instaló, pero no arrancó. Reinicia el PC para abrirlo.", "Lince was installed but didn’t start. Restart your PC to open it."),
                _ if u.remove => t("Hay archivos en uso. Reinicia el PC y vuelve a intentarlo.", "Some files are in use. Restart your PC and try again."),
                _ => t("No se pudieron copiar los archivos. Reinicia el PC y vuelve a intentarlo.", "The files couldn’t be copied. Restart your PC and try again."),
            }
            .into(),
            close,
        ),
    }
}

fn enabled(b: usize) -> bool {
    match b {
        SPANISH | ENGLISH => ui().state == State::Ask,
        _ => ui().state != State::Working,
    }
}

unsafe fn paint() {
    let u = ui();
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(u.hwnd, &mut ps);
    let (p, mid) = (&DARK, DT_VCENTER | DT_CENTER);
    let c = Canvas::new(hdc, px(W), px(H), p.bg);
    let r = |b: usize| BUTTONS[b].map(px);
    let hot = |b: usize| u.hover == Some(b) && enabled(b);
    let ring = |b: usize, grow: i32| {
        if u.keys && u.focus == b {
            let [l, t, r, b] = r(b);
            c.round([l - grow, t - grow, r + grow, b + grow], px(6) + grow, p.text);
        }
    };
    ring(CLOSE, 0);
    if enabled(CLOSE) {
        c.round(r(CLOSE), px(6), if hot(CLOSE) || u.keys && u.focus == CLOSE { p.sel } else { p.bg });
        c.text(u.fonts[3], if hot(CLOSE) { p.text } else { p.sub }, "\u{E711}", r(CLOSE), mid);
    }
    if enabled(SPANISH) {
        let ([l, t, _, b], [_, _, e, _]) = (r(SPANISH), r(ENGLISH));
        c.frame([l, t, e, b], px(6), p.line, p.card);
        for (b, name) in [(SPANISH, "Español"), (ENGLISH, "English")] {
            let on = lang::english() == (b == ENGLISH);
            let q = r(b);
            if on || hot(b) {
                c.round([q[0] + px(3), q[1] + px(3), q[2] - px(3), q[3] - px(3)], px(4), if on { p.key } else { p.sel });
            }
            if u.keys && u.focus == b {
                c.round([q[0] + px(14), q[3] - px(5), q[2] - px(14), q[3] - px(3)], px(1), ORANGE);
            }
            c.text(u.fonts[1], if on { p.text } else { p.sub }, name, q, mid);
        }
    }
    c.icon(u.icon, px(W - 104) / 2, px(64), px(104));
    let (title, about, button) = texts(u);
    c.text(u.fonts[0], p.text, title, [px(20), px(184), px(W - 20), px(218)], mid);
    c.text(u.fonts[1], p.sub, &about, [px(48), px(230), px(W - 48), px(310)], DT_CENTER | DT_WORDBREAK);
    if !button.is_empty() {
        ring(MAIN, px(3));
        c.round(r(MAIN), px(8), if hot(MAIN) { rgb(244, 152, 66) } else { ORANGE });
        c.text(u.fonts[2], rgb(32, 20, 10), button, r(MAIN), mid);
    }
    c.text(u.fonts[1], p.hint, VERSION, [px(20), px(H - 28), px(W - 14), px(H - 8)], DT_VCENTER | DT_RIGHT);
    c.finish(hdc);
    EndPaint(u.hwnd, &ps);
}

unsafe fn start() {
    let u = ui();
    let Ok(me) = std::env::current_exe() else { return };
    u.state = State::Working;
    InvalidateRect(u.hwnd, null(), 0);
    UpdateWindow(u.hwnd);
    // El usuario de ahora: al dar permiso puede entrar la cuenta de otro administrador.
    let env = |k| std::env::var(k).unwrap_or_default();
    let args = if u.remove { "--hacer quitar".into() } else { format!("--hacer instalar {} \"{}\\{}\"", u.choice, env("USERDOMAIN"), env("USERNAME")) };
    let (verb, file, args) = (w("runas"), w(&me.to_string_lossy()), w(&args));
    let mut e: SHELLEXECUTEINFOW = std::mem::zeroed();
    e.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    e.fMask = SEE_MASK_NOCLOSEPROCESS;
    e.hwnd = u.hwnd;
    e.lpVerb = verb.as_ptr();
    e.lpFile = file.as_ptr();
    e.lpParameters = args.as_ptr();
    e.nShow = SW_HIDE;
    if ShellExecuteExW(&mut e) != 0 && !e.hProcess.is_null() {
        u.job = e.hProcess;
        SetTimer(u.hwnd, T_WAIT, 100, None);
    } else {
        u.refused = true;
        u.state = State::Ask;
        InvalidateRect(u.hwnd, null(), 0);
    }
}

unsafe fn press(b: usize) {
    let u = ui();
    if !enabled(b) {
        return;
    }
    match b {
        SPANISH | ENGLISH => {
            u.choice = b as i32;
            lang::set(u.choice);
            u.shortcut = config::combo_name(installed_config(&dir().unwrap_or_default()).0[config::SHOW]);
        }
        MAIN if u.state == State::Ask => return start(),
        _ => {
            DestroyWindow(u.hwnd);
            return;
        }
    }
    InvalidateRect(u.hwnd, null(), 0);
}

fn over(lp: LPARAM) -> Option<usize> {
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    BUTTONS.iter().position(|b| {
        let [l, t, r, b] = b.map(px);
        (l..r).contains(&x) && (t..b).contains(&y)
    })
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if UI.is_null() {
        return DefWindowProcW(h, m, wp, lp);
    }
    let u = ui();
    match m {
        WM_PAINT => paint(),
        WM_ERASEBKGND => return 1,
        WM_NCHITTEST => {
            // Se arrastra desde cualquier sitio que no sea un botón.
            let mut p = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            ScreenToClient(h, &mut p);
            let b = over((p.x as u16 as isize) | (p.y as u16 as isize) << 16).filter(|&b| enabled(b));
            if u.hover != b {
                u.hover = b;
                InvalidateRect(h, null(), 0);
            }
            return if b.is_some() { HTCLIENT } else { HTCAPTION } as LRESULT;
        }
        WM_SETCURSOR if u.hover.is_some() => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_LBUTTONUP => {
            u.keys = false;
            if let Some(b) = over(lp) {
                press(b);
            }
        }
        WM_KEYDOWN => {
            let back = GetKeyState(VK_SHIFT as i32) < 0;
            match wp as u16 {
                VK_TAB | VK_LEFT | VK_RIGHT => {
                    let d = if back || wp as u16 == VK_LEFT { 3 } else { 1 };
                    u.focus = (1..=4).map(|n| (u.focus + d * n) % 4).find(|&b| enabled(b)).unwrap_or(MAIN);
                    u.keys = true;
                    InvalidateRect(h, null(), 0);
                }
                // Sin repetición: Intro mantenido no debe cerrar la ventana al terminar.
                VK_RETURN | VK_SPACE if lp >> 30 & 1 == 0 => press(u.focus),
                VK_ESCAPE => press(CLOSE),
                _ => {}
            }
        }
        WM_TIMER if wp == T_WAIT && WaitForSingleObject(u.job, 0) == WAIT_OBJECT_0 => {
            KillTimer(h, T_WAIT);
            let mut code = NO_COPY;
            GetExitCodeProcess(u.job, &mut code);
            CloseHandle(u.job);
            u.state = if code == OK { State::Done } else { State::Failed(code) };
            u.focus = MAIN;
            InvalidateRect(h, null(), 0);
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            look();
            SetWindowPos(h, null_mut(), r.left, r.top, px(W), px(H), SWP_NOZORDER | SWP_NOACTIVATE);
        }
        WM_CLOSE => press(CLOSE),
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn tarea() {
        let x = super::task_xml("PC\\Ana & <Luis>", "C:\\Program Files\\Lince\\lince.exe");
        assert!(x.contains("<UserId>PC\\Ana &amp; &lt;Luis&gt;</UserId>") && !x.contains("& ") && !x.contains("<Luis"));
        assert!(x.contains("<Command>C:\\Program Files\\Lince\\lince.exe</Command>"));
    }
}
