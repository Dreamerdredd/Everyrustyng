//! Ventana: barra de búsqueda, lista de resultados y panel de configuración (la misma ventana).

use crate::config::{self, Config, CTRL, FIELDS, SHIFT};
use crate::fold::fold;
use crate::helper::{self, Helper};
use crate::index::{Query, Scratch, TopK};
use crate::draw::{Canvas, Rc};
use crate::lang::{t, tf};
use crate::panel;
use crate::wide::{from_wide, w};
use crate::{calc, disk, hook, lang, settings, APPS, FAILED, PENDING, UI_HWND, VOLS};
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use crate::dll::{DwmGetColorizationColor, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData, COPYDATASTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_REPLACESEL, EM_SETSEL, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_SHOW: u32 = WM_APP + 1; // wparam: primera letra (0 = ninguna)
pub const WM_APP_CHAR: u32 = WM_APP + 2;
pub const WM_APP_INDEX: u32 = WM_APP + 3;
pub const WM_APP_COMBO: u32 = WM_APP + 4; // wparam: atajo pulsado mientras se graba
pub const WM_APP_ICON: u32 = WM_APP + 5; // wparam: icono; lparam: número de petición
pub const CLASS: &str = "LinceBuscador";
/// Destino especial que abre el panel de configuración.
pub const OWN_SETTINGS: &str = "lince:";
const T_REST: usize = 1;
const T_FADE: usize = 2;
const T_DISKS: usize = 3;
/// Sin usar la barra este tiempo (un tercio si está cerrada): fuera el ayudante y la memoria tocada.
const REST_MS: u32 = 15_000;

// Medidas a 96 ppp y tamaño 100 %.
const HEADER: i32 = 56;
const ROW: i32 = 52;
const GAP: i32 = 8;
const FOOTER: i32 = 34;
const STATUS: i32 = 44;
const TAG: i32 = 136;
const BUTTON: i32 = 40;
const EDGE: i32 = 6;

pub const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}

/// Colores de un tema.
pub struct Pal {
    pub bg: u32,
    pub card: u32, // tarjetas y fila bajo el puntero
    pub sel: u32,  // elegido
    pub key: u32,  // teclas y botones
    pub key_edge: u32,
    pub line: u32,
    pub text: u32,
    pub sub: u32,
    pub hint: u32,   // texto guía del cuadro vacío
    pub strong: u32, // acento si el de Windows no se ve
}
pub const DARK: Pal = Pal {
    bg: rgb(32, 32, 32),
    card: rgb(40, 40, 40),
    sel: rgb(50, 50, 50),
    key: rgb(58, 58, 58),
    key_edge: rgb(82, 82, 82),
    line: rgb(55, 55, 55),
    text: rgb(240, 240, 240),
    sub: rgb(160, 160, 160),
    hint: rgb(120, 120, 120),
    strong: rgb(210, 210, 210),
};
const LIGHT: Pal = Pal {
    bg: rgb(246, 246, 246),
    card: rgb(255, 255, 255),
    sel: rgb(230, 230, 230),
    key: rgb(252, 252, 252),
    key_edge: rgb(198, 198, 198),
    line: rgb(220, 220, 220),
    text: rgb(28, 28, 28),
    sub: rgb(96, 96, 96),
    hint: rgb(130, 130, 130),
    strong: rgb(60, 60, 60),
};

/// Extensiones cuyo icono es propio de cada archivo (se lee del archivo, no del tipo).
const OWN_ICON: &[&str] = &["exe", "lnk", "ico", "url", "com", "msi", "cpl", "scr", "appref-ms"];
/// Sitios llenos de archivos internos de programas ("\\." = carpetas ocultas como .git).
const INNER: &[&str] = &["\\AppData\\", "\\Windows\\", "\\ProgramData\\", "\\Program Files", "\\node_modules\\", "\\site-packages\\", "\\."];
/// Archivos que Windows sabe abrir como administrador.
const CAN_ADMIN: &[&str] = &["exe", "com", "bat", "cmd", "msc", "lnk"];

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Calc,
    App,
    Setting,
    Folder,
    File,
}

pub struct Item {
    pub kind: Kind,
    pub title: String,
    pub sub: String,
    pub target: String,
}

fn item(kind: Kind, title: String, sub: String, target: String) -> Item {
    Item { kind, title, sub, target }
}

fn ext(name: &str) -> Option<&str> {
    name.rfind('.').filter(|&p| p > 0).map(|p| &name[p + 1..])
}

fn has_ext(name: &str, list: &[&str]) -> bool {
    ext(name).is_some_and(|e| list.iter().any(|o| e.eq_ignore_ascii_case(o)))
}

/// Etiqueta de tipo a la derecha de cada resultado.
fn tag(it: &Item) -> String {
    match it.kind {
        Kind::Calc => t("Calculadora", "Calculator").into(),
        Kind::App => t("Aplicación", "App").into(),
        Kind::Setting => t("Configuración", "Settings").into(),
        Kind::Folder => t("Carpeta", "Folder").into(),
        Kind::File => match ext(&it.title).map(|e| e.to_ascii_lowercase()) {
            Some(e) if e == "exe" || e == "com" => t("Programa", "Program").into(),
            Some(e) if e == "msi" => t("Instalador", "Installer").into(),
            Some(e) if e == "lnk" || e == "url" => t("Acceso directo", "Shortcut").into(),
            Some(e) if e == "bat" || e == "cmd" || e == "ps1" => "Script".into(),
            Some(e) if e.len() <= 5 => tf!("Archivo {}", "{} file", e.to_ascii_uppercase()),
            _ => t("Archivo", "File").into(),
        },
    }
}

/// Siglas: "vsc" = Visual Studio Code.
fn initials_match(name: &[u8], pat: &[u8]) -> bool {
    let mut k = 0;
    let mut word_start = true;
    for &c in name {
        if c.is_ascii_alphanumeric() {
            if word_start {
                if k == pat.len() {
                    break;
                }
                if c != pat[k] {
                    return false;
                }
                k += 1;
            }
            word_start = false;
        } else {
            word_start = true;
        }
    }
    k == pat.len()
}

/// Calculadora, apps (máx. 5), configuración (máx. 3) y archivos/carpetas (máx. 30).
pub fn search(q: &str) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(v) = calc::eval(q) {
        let r = calc::format(v, q.contains(','));
        items.push(item(Kind::Calc, format!("= {r}"), q.trim().to_string(), r));
    }
    let query = Query::parse(q);
    let one = q.trim();
    let acronym = one.len() >= 2 && one.len() <= 6 && one.bytes().all(|c| c.is_ascii_alphanumeric());
    let pat = fold(one);
    {
        let apps = APPS.read().unwrap();
        let mut sc: Vec<(i32, usize)> = apps
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let by_name = query.score_text(&a.folded);
                let by_initials = (acronym && initials_match(&a.folded, &pat)).then_some(500);
                by_name.max(by_initials).map(|s| (s, i))
            })
            .collect();
        sc.sort_by(|a, b| b.0.cmp(&a.0));
        for &(_, i) in sc.iter().take(5) {
            let a = &apps[i];
            items.push(item(Kind::App, a.name.clone(), String::new(), a.target.clone()));
        }
    }
    let mut sc: Vec<_> = settings::all()
        .filter_map(|(name, keys, target)| query.score_text(&fold(&format!("{name} {keys}"))).map(|s| (s, name, target)))
        .collect();
    sc.sort_by(|a, b| b.0.cmp(&a.0));
    for &(_, name, target) in sc.iter().take(3) {
        if items.iter().any(|it| it.title == name) {
            continue; // ya salió como aplicación (Panel de control)
        }
        items.push(item(Kind::Setting, name.into(), String::new(), target.replace("C:\\Windows", &windows_dir())));
    }
    let vols = VOLS.read().unwrap();
    let mut top = TopK::new(400);
    let mut scr = Scratch::default();
    for (vi, v) in vols.iter().enumerate() {
        v.search(vi as u8, &query, &mut top, &mut scr);
    }
    // Entre los mejores por nombre, primero los archivos propios y después los internos de programas.
    let mut path = String::new();
    let mut best = top.into_sorted();
    for b in &mut best {
        if vols[b.1 as usize].path(b.2, &mut path) && INNER.iter().any(|p| path.contains(p)) {
            b.0 -= 250;
        }
    }
    best.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, vi, r) in best.into_iter().take(30) {
        let v = &vols[vi as usize];
        if !v.path(r, &mut path) {
            continue;
        }
        let cut = path.rfind('\\').unwrap_or(0);
        let kind = if v.is_dir(r as usize) { Kind::Folder } else { Kind::File };
        items.push(item(kind, path[cut + 1..].to_string(), path[..cut.max(2)].to_string(), path.clone()));
    }
    items
}

struct Icon {
    id: u32,
    key: String, // qué se pide (ver helper.rs) + destino
    icon: Option<HICON>, // None = pedido y aún sin respuesta
}

/// Lo que hay bajo el puntero.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Nothing,
    Back,
    Gear,
    Close,
    Row(usize),
    Button(usize, usize), // fila, botón
    Ctl(usize, usize),    // control del panel, trozo
}

pub struct St {
    hwnd: HWND,
    edit: HWND,
    pub cfg: Config,
    pub mon_dpi: u32,
    dpi: i32, // ppp del monitor × tamaño elegido
    pub mi: MONITORINFO,
    pub fonts: [HFONT; 5], // entrada, título, subtítulo, iconos, iconos pequeños
    pub pal: &'static Pal,
    bg: HBRUSH,
    accent: u32,
    items: Vec<Item>,
    icons: Vec<Icon>,
    next_id: u32,
    helper: Option<Helper>,
    apps_at: Option<Instant>,
    status: Option<&'static str>,
    pub note: String, // aviso en el pie: "Abriendo…", "Ruta copiada"
    pub sel: usize,
    top: usize,
    rows: usize, // filas que caben ahora mismo
    visible: bool,
    pub hover: Hit,
    fade: Option<(Instant, u32)>, // cerrándose: desde cuándo se desvanece y cuánto tarda (ms)
    keep: Option<Instant>,        // recién abierto algo con «Se queda»: perder el foco no cierra
    drag: Option<RECT>,           // tamaño al empezar a mover o estirar
    clicked: i32,                 // hora del último clic
    wheel: i32,                   // giro de rueda sin gastar (los paneles táctiles lo dan a trocitos)
    // Panel de configuración
    settings: bool,
    pub tab: usize,
    pub disks: Vec<disk::Info>,
    pub armed: bool,         // «Restablecer todo» espera la confirmación
    pub keys: bool,          // se maneja con el teclado: marcar el control elegido
    pub grab: Option<usize>, // control agarrado con el ratón
    anchor: (i32, i32),      // centro y borde superior del panel
}

static mut ST: *mut St = null_mut();

pub fn st() -> &'static mut St {
    unsafe { &mut *ST }
}
pub fn px(v: i32) -> i32 {
    v * st().dpi / 96
}
/// a × b / c redondeando: sin esto la barra se correría un píxel cada vez que se guarda su sitio.
pub fn ratio(a: i32, b: i32, c: i32) -> i32 {
    (a * b + c / 2) / c.max(1)
}
fn cfg(i: usize) -> i32 {
    st().cfg.0[i]
}

pub unsafe fn font(face: &str, size: i32, weight: i32) -> HFONT {
    let mut lf: LOGFONTW = std::mem::zeroed();
    lf.lfHeight = -size;
    lf.lfWeight = weight;
    lf.lfCharSet = 1 as _; // DEFAULT_CHARSET
    lf.lfQuality = 5 as _; // CLEARTYPE_QUALITY
    for (i, c) in face.encode_utf16().take(31).enumerate() {
        lf.lfFaceName[i] = c;
    }
    CreateFontIndirectW(&lf)
}

/// La primera letra si este Windows la tiene; si no, la segunda (las primeras son de Windows 11).
pub unsafe fn face(new: &'static str, old: &'static str) -> &'static str {
    let (dc, f) = (GetDC(null_mut()), font(new, 12, 400));
    let prev = SelectObject(dc, f);
    let mut b = [0u16; 32];
    GetTextFaceW(dc, 32, b.as_mut_ptr());
    SelectObject(dc, prev);
    DeleteObject(f);
    ReleaseDC(null_mut(), dc);
    if from_wide(&b) == new { new } else { old }
}

/// Letras y colores según el monitor y la configuración.
pub unsafe fn set_look() {
    let s = st();
    for o in s.fonts.into_iter().chain([s.bg]) {
        if !o.is_null() {
            DeleteObject(o);
        }
    }
    s.dpi = s.mon_dpi as i32 * cfg(config::SCALE) / 100;
    if s.settings {
        // El panel siempre entra entero en la pantalla.
        let a = s.mi.rcWork;
        s.dpi = s.dpi.min((a.bottom - a.top) * 96 / panel::H).min((a.right - a.left) * 96 / panel::W);
    }
    let f = face("Segoe UI Variable Text", "Segoe UI");
    let g = face("Segoe Fluent Icons", "Segoe MDL2 Assets");
    s.fonts = [font(f, px(18), 400), font(f, px(15), 600), font(f, px(12), 400), font(g, px(17), 400), font(g, px(14), 400)];
    let light = cfg(config::LIGHT) == 1;
    s.pal = if light { &LIGHT } else { &DARK };
    s.bg = CreateSolidBrush(s.pal.bg);
    SendMessageW(s.edit, WM_SETFONT, s.fonts[0] as usize, 1);
    let dark = !light as i32;
    DwmSetWindowAttribute(s.hwnd, 20, &dark as *const _ as _, 4); // modo oscuro
    DwmSetWindowAttribute(s.hwnd, 34, &s.pal.line as *const _ as _, 4); // color del borde
}

/// Pone en marcha los ajustes: atajos, discos, aspecto y tamaño.
unsafe fn apply() {
    lang::set(cfg(config::LANG));
    hook::HOTKEY.store(cfg(config::SHOW), Relaxed);
    hook::START_TYPING.store(cfg(config::START) == 1, Relaxed);
    crate::set_skip(cfg(config::SKIP) as u32);
    set_look();
    layout();
}

pub unsafe fn changed() {
    apply();
    if !st().cfg.save() {
        note(t("No se pudo guardar la configuración: el cambio dura hasta cerrar Lince", "Couldn’t save the settings: the change lasts until Lince closes"));
    }
}

pub unsafe fn redraw() {
    InvalidateRect(st().hwnd, null(), 0);
}

pub unsafe fn note(t: &str) {
    st().note = t.into();
    redraw();
}

pub fn run(cfg: Config) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(null());
        let cls = w(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            w("Lince").as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0, 0, 10, 10,
            null_mut(), null_mut(), hinst, null(),
        );
        let edit = CreateWindowExW(
            0,
            w("EDIT").as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            0, 0, 10, 10,
            hwnd, null_mut(), hinst, null(),
        );
        EDIT_PROC.store(SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize), Relaxed);
        ST = Box::into_raw(Box::new(St {
            hwnd,
            edit,
            cfg,
            mon_dpi: 96,
            dpi: 96,
            mi: std::mem::zeroed(),
            fonts: [null_mut(); 5],
            pal: &DARK,
            bg: null_mut(),
            accent: 0,
            items: Vec::new(),
            icons: Vec::new(),
            next_id: 0,
            helper: None,
            apps_at: None,
            status: None,
            note: String::new(),
            sel: 0,
            top: 0,
            rows: 0,
            visible: false,
            hover: Hit::Nothing,
            fade: None,
            keep: None,
            drag: None,
            clicked: 0,
            wheel: 0,
            settings: false,
            tab: 0,
            disks: Vec::new(),
            armed: false,
            keys: false,
            grab: None,
            anchor: (0, 0),
        }));
        let round: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(hwnd, 33, &round as *const _ as _, 4);
        set_monitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY));
        apply();
        UI_HWND.store(hwnd as isize, Relaxed);
        disk::scan();
        hook::start();
        start_helper();
        rest_later();

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if (m.message == WM_KEYDOWN || m.message == WM_SYSKEYDOWN) && st().visible && on_key(m.wParam as u16, m.lParam >> 30 & 1 != 0) {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Abre el ayudante si no está; le pide también la lista de apps si es vieja.
unsafe fn start_helper() {
    let s = st();
    if s.helper.as_mut().is_some_and(|h| h.alive()) {
        return;
    }
    let old = s.apps_at.map_or(true, |t| t.elapsed().as_secs() > 600);
    s.helper = Helper::start(s.hwnd, old);
}

unsafe fn ask(what: char, id: u32, target: &str) {
    start_helper();
    if let Some(h) = &mut st().helper {
        h.send(what, id, target);
    }
}

unsafe fn rest_later() {
    SetTimer(st().hwnd, T_REST, if st().visible { REST_MS } else { REST_MS / 3 }, None);
}

/// Nadie usa la barra: fuera el ayudante y la memoria tocada, aunque la barra siga a la vista.
unsafe fn rest() {
    let s = st();
    if s.apps_at.is_none() && s.helper.as_mut().is_some_and(|h| h.alive()) {
        return; // aún está leyendo la lista de apps (arranque con el disco ocupado)
    }
    KillTimer(s.hwnd, T_REST);
    s.helper = None;
    if s.visible {
        s.icons.retain(|i| i.icon.is_some()); // los que no llegaron se volverán a pedir
    } else {
        clear_icons();
    }
    crate::trim();
}

unsafe fn clear_icons() {
    for i in std::mem::take(&mut st().icons) {
        if let Some(h) = i.icon.filter(|h| !h.is_null()) {
            DestroyIcon(h);
        }
    }
}

unsafe fn set_monitor(mon: HMONITOR) {
    let s = st();
    let mut dx = GetDpiForWindow(s.hwnd); // con un solo monitor, la ventana ya está en él
    if GetSystemMetrics(SM_CMONITORS) > 1 {
        crate::dll::GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut 0);
    }
    s.mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(mon, &mut s.mi);
    if dx != s.mon_dpi {
        s.mon_dpi = dx;
        set_look();
    }
}

unsafe fn show(first: Option<char>) {
    let s = st();
    s.keep = None;
    stay();
    if !s.visible {
        let (mut argb, mut opaque) = (0u32, 0);
        DwmGetColorizationColor(&mut argb, &mut opaque);
        s.accent = rgb((argb >> 16) & 255, (argb >> 8) & 255, argb & 255);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        set_monitor(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST));
        SetWindowTextW(s.edit, w("").as_ptr());
        refresh(false);
        ShowWindow(s.hwnd, SW_SHOW);
        s.visible = true;
        start_helper();
    } else if first.is_some() {
        if s.settings {
            set_settings(false);
        }
        SetWindowTextW(s.edit, w("").as_ptr());
    } else {
        SendMessageW(s.edit, EM_SETSEL, 0, -1);
    }
    // Tomar el primer plano aunque lo tenga el menú Inicio.
    hook::send_mask();
    if SetForegroundWindow(s.hwnd) == 0 {
        let fg = GetForegroundWindow();
        let ft = GetWindowThreadProcessId(fg, null_mut());
        let me = GetCurrentThreadId();
        AttachThreadInput(me, ft, 1);
        BringWindowToTop(s.hwnd);
        SetForegroundWindow(s.hwnd);
        AttachThreadInput(me, ft, 0);
    }
    focus();
    if let Some(c) = first {
        SendMessageW(s.edit, WM_CHAR, c as usize, 0);
    }
    rest_later();
}

unsafe fn focus() {
    let s = st();
    SetFocus(if s.settings { s.hwnd } else { s.edit });
}

unsafe fn hide() {
    let s = st();
    if !s.visible {
        return;
    }
    s.visible = false;
    ShowWindow(s.hwnd, SW_HIDE);
    stay();
    s.keep = None;
    s.hover = Hit::Nothing;
    if s.settings {
        set_settings(false);
    }
    s.items = Vec::new();
    rest_later();
}

/// Se despide sin prisas: sigue a la vista `wait` ms y se desvanece en `dur` ms.
/// Tocar la barra mientras tanto la conserva (ver `stay`).
unsafe fn leave(wait: u32, dur: u32) {
    let s = st();
    let mut animate = 1i32;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut animate as *mut _ as _, 0);
    // Con las animaciones de Windows apagadas espera igual, pero no se desvanece.
    s.fade = Some((Instant::now() + Duration::from_millis(wait as u64), if animate != 0 { dur } else { 0 }));
    SetTimer(s.hwnd, T_FADE, wait.max(10), None);
}

/// Anula la despedida. Lo que se estaba abriendo aún puede quitarle el foco: eso tampoco la cierra.
unsafe fn stay() {
    let s = st();
    if s.fade.take().is_some() {
        s.keep = Some(Instant::now());
        KillTimer(s.hwnd, T_FADE);
        let ex = GetWindowLongPtrW(s.hwnd, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED as isize != 0 {
            SetWindowLongPtrW(s.hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
            redraw();
        }
    }
}

unsafe fn fade_step() {
    let s = st();
    let Some((from, dur)) = s.fade else { return };
    let t = from.elapsed().as_millis() as u32;
    if t >= dur {
        return hide();
    }
    SetWindowLongPtrW(s.hwnd, GWL_EXSTYLE, GetWindowLongPtrW(s.hwnd, GWL_EXSTYLE) | WS_EX_LAYERED as isize);
    SetLayeredWindowAttributes(s.hwnd, 0, (255 - t * 255 / dur) as u8, LWA_ALPHA);
    SetTimer(s.hwnd, T_FADE, 10, None);
}

unsafe fn set_settings(on: bool) {
    let s = st();
    if on && !s.settings {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(s.hwnd, &mut r);
        s.anchor = ((r.left + r.right) / 2, r.top);
        s.tab = 0;
    }
    s.settings = on;
    s.armed = false;
    s.keys = false;
    s.grab = None;
    s.hover = Hit::Nothing;
    hook::RECORDING.store(false, Relaxed);
    s.items = Vec::new();
    s.status = None;
    s.note.clear();
    s.sel = 0;
    s.top = 0;
    ShowWindow(s.edit, if on { SW_HIDE } else { SW_SHOW });
    if on {
        set_look();
        layout();
    } else {
        s.disks = Vec::new();
        set_look();
        refresh(false);
    }
    if s.visible {
        focus();
    }
}

/// Busca lo escrito. `keep`: mismo texto con el índice cambiado, así que no se pierde la fila elegida.
unsafe fn refresh(keep: bool) {
    let s = st();
    let mut buf = [0u16; 512];
    let n = GetWindowTextW(s.edit, buf.as_mut_ptr(), 512) as usize;
    let q = String::from_utf16_lossy(&buf[..n]);
    let empty = q.trim().is_empty();
    let new = if empty { Vec::new() } else { search(&q) };
    let old = std::mem::replace(&mut s.items, new);
    s.status = if empty || !s.items.is_empty() {
        None
    } else if PENDING.load(Relaxed) > 0 {
        Some(t("Leyendo los discos por primera vez…", "Reading your drives for the first time…"))
    } else if FAILED.load(Relaxed) > 0 && VOLS.read().unwrap().is_empty() {
        Some(t("Sin acceso a los discos: Lince debe ejecutarse como administrador", "No access to your drives: Lince must run as administrator"))
    } else {
        Some(t("Sin resultados. Prueba con menos letras o con otra palabra.", "No results. Try fewer letters or another word."))
    };
    let same = old.get(s.sel).filter(|_| keep).and_then(|o| s.items.iter().position(|i| i.target == o.target));
    s.sel = same.unwrap_or(0);
    if same.is_none() {
        s.top = 0;
        s.note.clear();
    }
    if s.icons.len() > 200 {
        clear_icons();
    }
    layout();
}

/// Alto de todo lo que no son filas.
fn extra() -> i32 {
    px(HEADER) + px(GAP) + px(FOOTER)
}

/// Dónde va la barra con `n` resultados: izquierda, arriba, derecha, abajo, en píxeles de pantalla.
pub fn place(c: &Config, mi: &MONITORINFO, mon_dpi: i32, n: i32, status: bool) -> Rc {
    let d = mon_dpi * c.0[config::SCALE] / 100;
    let p = |v: i32| v * d / 96;
    let (area, mon) = (mi.rcWork, mi.rcMonitor);
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    // Barra de tareas auto-ocultable (área libre = pantalla entera): dejarle sitio.
    let bottom = match c.0[config::POS] {
        config::MANUAL => area.bottom,
        _ if area.bottom < mon.bottom => area.bottom - p(12),
        _ => mon.bottom - 80 * mon_dpi / 96,
    };
    let extra = p(HEADER) + p(GAP) + p(FOOTER);
    let fit = ((bottom - area.top - extra) / p(ROW).max(1)).max(1);
    let h = match c.0[config::ROWS].min(fit).min(n) {
        0 if status => p(HEADER) + p(STATUS),
        0 => p(HEADER),
        rows => extra + rows * p(ROW),
    };
    let wd = p(c.0[config::WIDTH]).min(aw);
    let (cx, y) = match c.0[config::POS] {
        0 => (5000, bottom),
        1 => (5000, area.top + ah / 4),
        2 => (5000, area.top + p(48)),
        _ => (c.0[config::X], area.top + ratio(ah, c.0[config::Y], 10000)),
    };
    let x = (area.left + ratio(aw, cx, 10000) - wd / 2).min(area.right - wd).max(area.left);
    let y = y.min(bottom - h).max(area.top); // si no cabe hacia abajo, crece hacia arriba
    [x, y, x + wd, y + h]
}

/// Coloca la ventana según el contenido y la configuración.
unsafe fn layout() {
    let s = st();
    if s.drag.is_some() {
        return;
    }
    let [l, t, r, b] = if s.settings {
        // El panel se queda donde se abrió, aunque se cambie el sitio de la barra.
        let (a, w, h) = (s.mi.rcWork, px(panel::W), px(panel::H));
        let x = (s.anchor.0 - w / 2).min(a.right - w).max(a.left);
        let y = s.anchor.1.min(a.bottom - h).max(a.top);
        [x, y, x + w, y + h]
    } else {
        place(&s.cfg, &s.mi, s.mon_dpi as i32, s.items.len() as i32, s.status.is_some())
    };
    let z = if cfg(config::TOPMOST) == 1 { HWND_TOPMOST } else { HWND_NOTOPMOST };
    SetWindowPos(s.hwnd, z, l, t, r - l, b - t, SWP_NOACTIVATE);
    fit_children(r - l, b - t);
    scroll_to_sel();
}

unsafe fn fit_children(wd: i32, h: i32) {
    let s = st();
    s.rows = if s.settings { 0 } else { ((h - extra()) / px(ROW)).max(0) as usize };
    let eh = px(26);
    SetWindowPos(s.edit, null_mut(), px(52), (px(HEADER) - eh) / 2, wd - px(52 + 12 + 2 * BUTTON), eh, SWP_NOZORDER | SWP_NOACTIVATE);
    redraw();
}

unsafe fn scroll_to_sel() {
    let s = st();
    if s.settings {
        return;
    }
    if s.sel < s.top {
        s.top = s.sel;
    } else if s.rows > 0 && s.sel >= s.top + s.rows {
        s.top = s.sel + 1 - s.rows;
    }
    s.top = s.top.min(s.items.len().saturating_sub(s.rows));
    redraw();
}

unsafe fn select(i: usize) {
    let s = st();
    if i != s.sel {
        s.sel = i;
        s.note.clear();
    }
    scroll_to_sel();
}

unsafe fn move_sel(d: i32) {
    let n = st().items.len() as i32;
    if n > 0 {
        select((st().sel as i32 + d).clamp(0, n - 1) as usize);
    }
}

/// Se movió la ventana o cambió su tamaño con el ratón: guardar cómo quedó.
unsafe fn dragged() {
    let s = st();
    let Some(a) = s.drag.take() else { return };
    let mut b: RECT = std::mem::zeroed();
    GetWindowRect(s.hwnd, &mut b);
    let (w0, h0, w1, h1) = (a.right - a.left, a.bottom - a.top, b.right - b.left, b.bottom - b.top);
    if (a.left, a.top, w0, h0) == (b.left, b.top, w1, h1) {
        return;
    }
    set_monitor(MonitorFromWindow(s.hwnd, MONITOR_DEFAULTTONEAREST));
    if s.settings {
        s.anchor = ((b.left + b.right) / 2, b.top); // mover el panel no mueve la barra
        return layout();
    }
    let mut set = |i: usize, v: i32| s.cfg.0[i] = v.clamp(FIELDS[i].2, FIELDS[i].3);
    if w1 != w0 {
        set(config::WIDTH, ratio(w1, 96, s.dpi));
    }
    if h1 != h0 {
        set(config::ROWS, (h1 - extra() + px(ROW) / 2) / px(ROW));
    }
    if (w1, h1) == (w0, h0) {
        set(config::POS, config::MANUAL);
    }
    let area = s.mi.rcWork;
    set(config::X, ratio((b.left + b.right) / 2 - area.left, 10000, area.right - area.left));
    set(config::Y, ratio(b.top - area.top, 10000, area.bottom - area.top));
    changed();
}

/// Carpeta de Windows. Se pregunta al sistema: las variables de entorno las puede cambiar cualquiera.
pub fn windows_dir() -> String {
    let mut dir = [0u16; 260];
    unsafe { GetWindowsDirectoryW(dir.as_mut_ptr(), 260) };
    from_wide(&dir)
}

fn open(target: &str, select: bool) {
    // Lince corre como administrador; explorer.exe pasa la orden al Explorador ya abierto,
    // así lo que se abre NO hereda permisos de administrador.
    unsafe { AllowSetForegroundWindow(u32::MAX) };
    let arg = if select { format!("/select,\"{target}\"") } else { format!("\"{target}\"") };
    let _ = std::process::Command::new(windows_dir() + "\\explorer.exe").raw_arg(arg).spawn();
}

unsafe fn copy_text(text: &str) -> bool {
    let v = w(text);
    if OpenClipboard(st().hwnd) == 0 {
        return false;
    }
    EmptyClipboard();
    let mut ok = false;
    let h = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2);
    if !h.is_null() {
        let p = GlobalLock(h) as *mut u16;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
            GlobalUnlock(h);
            ok = !SetClipboardData(13, h as _).is_null(); // CF_UNICODETEXT; el portapapeles se queda con la memoria
        }
    }
    CloseClipboard();
    ok
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Open,
    Folder,
    Admin,
    Copy,
}

/// Botones que salen al pasar el ratón por un resultado, de izquierda a derecha.
fn buttons(it: &Item) -> &'static [Act] {
    match it.kind {
        Kind::App => &[Act::Admin],
        Kind::Calc => &[Act::Copy],
        Kind::Setting => &[],
        Kind::File if has_ext(&it.title, CAN_ADMIN) => &[Act::Admin, Act::Folder, Act::Copy],
        Kind::File | Kind::Folder => &[Act::Folder, Act::Copy],
    }
}

/// (icono, texto, atajo)
fn describe(a: Act) -> (&'static str, &'static str, usize) {
    match a {
        Act::Open => ("", t("Abrir", "Open"), config::OPEN),
        Act::Folder => ("\u{E838}", t("Abrir su carpeta", "Open its folder"), config::FOLDER),
        Act::Admin => ("\u{E7EF}", t("Abrir como administrador", "Run as administrator"), config::ADMIN),
        Act::Copy => ("\u{E8C8}", t("Copiar", "Copy"), config::COPY),
    }
}

unsafe fn activate(act: Act) {
    let s = st();
    let Some(it) = s.items.get(s.sel) else { return };
    let (kind, title, target) = (it.kind, it.title.clone(), it.target.clone());
    if act == Act::Copy || kind == Kind::Calc {
        // Copiar no abre nada: la barra sigue ahí.
        return note(&if copy_text(&target) { tf!("Copiado: {target}", "Copied: {target}") } else { t("Otro programa tiene ocupado el portapapeles", "Another program is using the clipboard").into() });
    }
    if target == OWN_SETTINGS {
        return set_settings(true);
    }
    // La barra puede llevar un rato abierta: el Explorador abriría «Documentos» si ya no existe.
    if matches!(kind, Kind::File | Kind::Folder) && !std::path::Path::new(&target).exists() {
        return note(&tf!("«{title}» ya no existe", "“{title}” no longer exists"));
    }
    if act == Act::Admin {
        if kind != Kind::App && !(kind == Kind::File && has_ext(&title, CAN_ADMIN)) {
            return note(&tf!("«{title}» no es un programa: no se abre como administrador", "“{title}” is not a program: it can’t run as administrator"));
        }
        AllowSetForegroundWindow(u32::MAX);
        ask(helper::RUN_ADMIN, 0, &target);
        note(&tf!("Abriendo «{title}» como administrador…", "Opening “{title}” as administrator…"));
    } else if act == Act::Folder && matches!(kind, Kind::File | Kind::Folder) {
        open(&target, true);
        note(&tf!("Mostrando «{title}» en su carpeta…", "Showing “{title}” in its folder…"));
    } else {
        open(&target, false);
        note(&tf!("Abriendo «{title}»…", "Opening “{title}”…"));
    }
    match cfg(config::ONOPEN) {
        config::SOFT => leave(900, 250),
        config::STAY => s.keep = Some(Instant::now()),
        _ => hide(),
    }
}

/// Teclas (llegan al cuadro de texto; se atienden antes). true = atendida.
/// `held`: repetición por mantenerla pulsada; sirve para moverse, no para abrir lo mismo diez veces.
unsafe fn on_key(vk: u16, held: bool) -> bool {
    let s = st();
    rest_later();
    if s.fade.is_some() && (held || vk == VK_RETURN) {
        return true; // ya se está abriendo
    }
    if !hook::is_modifier(vk as u32) {
        stay();
    }
    let combo = hook::mods(GetKeyState) | (vk & 0xFF) as i32;
    let digit = (0x31..=0x39).contains(&vk) && combo & !0xFF == CTRL;
    if held && (vk == VK_RETURN || digit || s.cfg.0[config::OPEN..=config::CONFIG].contains(&combo)) {
        return true;
    }
    if combo == cfg(config::CONFIG) {
        set_settings(!s.settings);
        return true;
    }
    if s.settings {
        if vk == VK_ESCAPE {
            set_settings(false);
            return true;
        }
        return panel::key(vk, combo & SHIFT != 0);
    }
    match vk {
        VK_DOWN => move_sel(1),
        VK_UP => move_sel(-1),
        VK_TAB => move_sel(if combo & SHIFT != 0 { -1 } else { 1 }),
        VK_NEXT => move_sel(s.rows as i32),
        VK_PRIOR => move_sel(-(s.rows as i32)),
        _ if combo == cfg(config::OPEN) => activate(Act::Open),
        _ if combo == cfg(config::FOLDER) => activate(Act::Folder),
        _ if combo == cfg(config::ADMIN) => activate(Act::Admin),
        _ if combo == cfg(config::COPY) => {
            // Con texto seleccionado copia el texto; si no, la ruta (o el resultado).
            let (mut a, mut b) = (0u32, 0u32);
            SendMessageW(s.edit, EM_GETSEL, &mut a as *mut _ as usize, &mut b as *mut _ as isize);
            if a != b {
                return false;
            }
            activate(Act::Copy);
        }
        VK_ESCAPE => hide(),
        VK_RETURN if combo & SHIFT != 0 => activate(Act::Folder),
        VK_RETURN => activate(Act::Open),
        // El cuadro de texto clásico no trae ni Ctrl+A ni Ctrl+Retroceso.
        0x41 if combo == CTRL | 0x41 => {
            SendMessageW(s.edit, EM_SETSEL, 0, -1);
        }
        VK_BACK if combo == CTRL | VK_BACK as i32 => delete_word(),
        // Ctrl+1…9: abrir esa fila directamente.
        _ if digit => {
            let i = s.top + (vk - 0x31) as usize;
            if i < s.items.len() && i < s.top + s.rows {
                select(i);
                activate(Act::Open);
            }
        }
        _ => return false,
    }
    true
}

/// Borra lo seleccionado o la palabra anterior.
unsafe fn delete_word() {
    let s = st();
    let (mut a, mut b) = (0u32, 0u32);
    SendMessageW(s.edit, EM_GETSEL, &mut a as *mut _ as usize, &mut b as *mut _ as isize);
    if a == b {
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(s.edit, buf.as_mut_ptr(), 512) as usize;
        a = word_start(&buf[..n], a as usize) as u32;
    }
    SendMessageW(s.edit, EM_SETSEL, a as usize, b as isize);
    SendMessageW(s.edit, EM_REPLACESEL, 1, w("").as_ptr() as isize);
}

/// Principio de la palabra que termina en `end`.
fn word_start(t: &[u16], end: usize) -> usize {
    let t = &t[..end.min(t.len())];
    let word = t.iter().rposition(|&c| c != 32).map_or(0, |p| p + 1);
    t[..word].iter().rposition(|&c| c == 32).map_or(0, |p| p + 1)
}

/// Icono que el propio programa, carpeta o tipo de archivo trae (el mismo que muestra el Explorador).
/// None = pedido al ayudante, llega enseguida; Some(nulo) = no tiene.
unsafe fn icon_of(it: &Item) -> Option<HICON> {
    let key = match it.kind {
        Kind::App => format!("{}{}", helper::ICON_APP, it.target),
        Kind::Folder => format!("{}{}", helper::ICON_OWN, it.target),
        Kind::File if has_ext(&it.title, OWN_ICON) => format!("{}{}", helper::ICON_OWN, it.target),
        Kind::File => format!("{}x.{}", helper::ICON_TYPE, ext(&it.title).unwrap_or("")),
        _ => return Some(null_mut()),
    };
    let s = st();
    if let Some(i) = s.icons.iter().find(|i| i.key == key) {
        return i.icon;
    }
    s.next_id += 1;
    ask(key.as_bytes()[0] as char, s.next_id, &key[1..]);
    s.icons.push(Icon { id: s.next_id, key, icon: None });
    None
}

/// Color de acento de Windows, o uno neutro si no se distinguiría del fondo.
pub fn accent() -> u32 {
    let s = st();
    let light = |c: u32| ((c & 255) * 3 + (c >> 8 & 255) * 6 + (c >> 16 & 255)) as i32 / 10;
    if (light(s.accent) - light(s.pal.bg)).abs() < 70 { s.pal.strong } else { s.accent }
}

unsafe fn paint() {
    let s = st();
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(s.hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(s.hwnd, &mut rc);
    let (p, y0, mid) = (s.pal, px(HEADER), DT_VCENTER | DT_CENTER);
    let c = Canvas::new(hdc, rc.right, rc.bottom, p.bg);
    // Cabecera: lupa (o volver), configuración y cerrar.
    let button = |hit: Hit, glyph: &str| {
        let r = button_rect(hit, rc.right);
        if s.hover == hit {
            c.round(r, px(6), p.sel);
        }
        c.text(s.fonts[3], if s.hover == hit { p.text } else { p.sub }, glyph, r, mid);
    };
    button(Hit::Close, "\u{E711}");
    if s.settings {
        button(Hit::Back, "\u{E72B}");
        c.text(s.fonts[0], p.text, t("Configuración", "Settings"), [px(56), 0, rc.right - px(60), y0], DT_VCENTER);
        panel::paint(&c);
    } else {
        button(Hit::Gear, "\u{E713}");
        c.text(s.fonts[3], p.sub, "\u{E721}", [px(10), 0, px(50), y0], mid);
        if rc.bottom > y0 {
            c.round([0, y0, rc.right, y0 + 1], 0, p.line);
        }
        if let Some(msg) = s.status {
            c.text(s.fonts[2], p.sub, msg, [px(52), y0, rc.right - px(16), y0 + px(STATUS)], DT_VCENTER | DT_END_ELLIPSIS);
        }
        for i in s.top..s.items.len().min(s.top + s.rows) {
            paint_item(&c, i, rc.right);
        }
        if s.rows > 0 {
            paint_footer(&c, rc.right, rc.bottom);
        }
    }
    c.finish(hdc);
    EndPaint(s.hwnd, &ps);
}

fn button_rect(h: Hit, right: i32) -> Rc {
    let (t, b) = (px((HEADER - BUTTON) / 2), px((HEADER + BUTTON) / 2));
    match h {
        Hit::Back => [px(8), t, px(8 + BUTTON), b],
        Hit::Gear => [right - px(10 + 2 * BUTTON), t, right - px(10 + BUTTON), b],
        _ => [right - px(8 + BUTTON), t, right - px(8), b],
    }
}

fn row_rect(i: usize, right: i32) -> Rc {
    let y = px(HEADER) + px(GAP / 2) + (i - st().top) as i32 * px(ROW);
    [px(6), y, right - px(6), y + px(ROW)]
}

/// Botón `n` de los `of` que lleva una fila.
fn row_button(i: usize, n: usize, of: usize, right: i32) -> Rc {
    let r = row_rect(i, right);
    let x = r[2] - px(8) - (of - n) as i32 * px(36);
    [x, r[1] + px(10), x + px(34), r[3] - px(10)]
}

unsafe fn paint_item(c: &Canvas, i: usize, right: i32) {
    let s = st();
    let (p, it) = (s.pal, &s.items[i]);
    let r = row_rect(i, right);
    let [_, y, _, b] = r;
    let over = matches!(s.hover, Hit::Row(h) | Hit::Button(h, _) if h == i);
    if i == s.sel {
        c.round(r, px(6), p.sel);
        c.round([r[0], y + px(16), r[0] + px(3), b - px(16)], px(1), accent());
    } else if over {
        c.round(r, px(6), p.card);
    }
    match icon_of(it) {
        None => {}
        Some(h) if !h.is_null() => c.icon(h, px(14), y + (px(ROW) - px(32)) / 2, px(32)),
        _ => {
            let glyph = match it.kind {
                Kind::Calc => "\u{E8EF}",
                Kind::Setting => "\u{E713}",
                Kind::App => "\u{E71D}",
                Kind::Folder => "\u{E8B7}",
                Kind::File => "\u{E8A5}",
            };
            let color = if it.kind == Kind::Calc || it.kind == Kind::Setting { accent() } else { p.sub };
            c.text(s.fonts[3], color, glyph, [px(14), y, px(46), b], DT_VCENTER | DT_CENTER);
        }
    }
    let end = right - px(16);
    let list = buttons(it);
    if over && !list.is_empty() {
        for (n, a) in list.iter().enumerate() {
            let q = row_button(i, n, list.len(), right);
            let hot = s.hover == Hit::Button(i, n);
            c.frame(q, px(5), p.key_edge, if hot { p.key_edge } else { p.key });
            c.text(s.fonts[4], if hot { p.text } else { p.sub }, describe(*a).0, q, DT_VCENTER | DT_CENTER);
        }
    } else {
        c.text(s.fonts[2], p.sub, &tag(it), [end - px(TAG), y, end - px(18), b], DT_VCENTER | DT_RIGHT);
        if i - s.top < 9 {
            // Número para Ctrl+1…9.
            c.text(s.fonts[2], p.sub, &(i - s.top + 1).to_string(), [end - px(14), y, end, b], DT_VCENTER | DT_RIGHT);
        }
    }
    let (l, e) = (px(58), end - px(TAG));
    if it.sub.is_empty() {
        c.text(s.fonts[1], p.text, &it.title, [l, y, e, b], DT_VCENTER | DT_END_ELLIPSIS);
    } else {
        c.text(s.fonts[1], p.text, &it.title, [l, y + px(7), e, y + px(29)], DT_END_ELLIPSIS);
        c.text(s.fonts[2], p.sub, &it.sub, [l, y + px(28), e, y + px(47)], DT_PATH_ELLIPSIS);
    }
}

/// Pie: el último aviso o las teclas que se pueden usar. Marca al lado de por dónde va la lista.
unsafe fn paint_footer(c: &Canvas, right: i32, bottom: i32) {
    let s = st();
    let p = s.pal;
    let (n, rows, track) = (s.items.len() as i32, s.rows as i32, s.rows as i32 * px(ROW));
    if n > rows {
        let len = (track * rows / n).max(px(16));
        let t = px(HEADER) + px(GAP / 2) + (track * s.top as i32 / n).min(track - len);
        c.round([right - px(4), t, right - px(2), t + len], px(1), p.sub);
    }
    let (y, f) = (bottom - px(FOOTER), s.fonts[2]);
    c.round([0, y, right, y + 1], 0, p.line);
    let middle = (y + bottom) / 2;
    if !s.note.is_empty() {
        return c.text(f, p.text, &s.note, [px(16), y, right - px(16), bottom], DT_VCENTER | DT_END_ELLIPSIS);
    }
    let copy = if s.items.get(s.sel).is_some_and(|i| i.kind == Kind::Calc) { t("Copiar", "Copy") } else { t("Copiar ruta", "Copy path") };
    let mut keys = vec![
        (VK_RETURN as i32, t("Abrir", "Open")),
        (cfg(config::FOLDER), t("Carpeta", "Folder")),
        (cfg(config::COPY), copy),
        (cfg(config::ADMIN), t("Administrador", "Administrator")),
    ];
    if let Hit::Button(i, b) = s.hover {
        // Explica el botón que se está señalando.
        if let Some(a) = s.items.get(i).and_then(|it| buttons(it).get(b)) {
            let (_, name, key) = describe(*a);
            keys = vec![(cfg(key), name)];
        }
    }
    let mut x = px(14);
    for (combo, name) in keys {
        let caps: i32 = config::combo_keys(combo).iter().map(|k| (c.width(f, k) + px(14)).max(px(20)) + px(4)).sum();
        let e = x + caps + px(3) + c.width(f, name);
        if e > right - px(8) {
            break; // barra estrecha: solo las que caben enteras
        }
        panel::keycaps(c, combo, x + caps - px(4), middle, 20);
        c.text(f, p.sub, name, [x + caps + px(3), y, e + px(4), bottom], DT_VCENTER);
        x = e + px(18);
    }
}

fn point(lp: LPARAM) -> (i32, i32) {
    (lp as i16 as i32, (lp >> 16) as i16 as i32)
}

unsafe fn hit(x: i32, y: i32) -> Hit {
    let s = st();
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(s.hwnd, &mut rc);
    let inside = |r: Rc| (r[0]..r[2]).contains(&x) && (r[1]..r[3]).contains(&y);
    let head = if s.settings { [Hit::Back, Hit::Close] } else { [Hit::Gear, Hit::Close] };
    if let Some(h) = head.into_iter().find(|&h| inside(button_rect(h, rc.right))) {
        return h;
    }
    if s.settings {
        return panel::hit(x, y);
    }
    for i in s.top..s.items.len().min(s.top + s.rows) {
        if inside(row_rect(i, rc.right)) {
            let n = buttons(&s.items[i]).len();
            return (0..n).find(|&b| inside(row_button(i, b, n, rc.right))).map_or(Hit::Row(i), |b| Hit::Button(i, b));
        }
    }
    Hit::Nothing
}

unsafe fn click(x: i32, y: i32, right_button: bool) {
    let s = st();
    rest_later();
    // Doble clic por costumbre: el segundo no cuenta (salvo en el panel, donde se pulsa seguido).
    let now = GetMessageTime();
    let double = now.wrapping_sub(std::mem::replace(&mut s.clicked, now)) < GetDoubleClickTime() as i32;
    let h = hit(x, y);
    if double && (!matches!(h, Hit::Ctl(..)) || s.armed) {
        return;
    }
    stay();
    if hook::RECORDING.swap(false, Relaxed) {
        note("");
    }
    match h {
        Hit::Row(i) | Hit::Button(i, _) if right_button => {
            select(i);
            activate(Act::Folder);
        }
        _ if right_button => {}
        Hit::Back => set_settings(false),
        Hit::Gear => set_settings(true),
        Hit::Close => hide(),
        Hit::Row(i) => {
            select(i);
            activate(Act::Open);
        }
        Hit::Button(i, b) => {
            select(i);
            if let Some(a) = s.items.get(i).and_then(|it| buttons(it).get(b)) {
                activate(*a);
            }
        }
        Hit::Ctl(i, part) => {
            if panel::mouse_down(i, part, x, y) {
                s.grab = Some(i);
                SetCapture(s.hwnd);
                redraw();
            }
        }
        Hit::Nothing => {}
    }
}

unsafe fn mouse_move(x: i32, y: i32) {
    let s = st();
    if let Some(i) = s.grab {
        return panel::mouse_drag(i, x, y);
    }
    let h = hit(x, y);
    if h != s.hover {
        if s.hover == Hit::Nothing {
            let mut t: TRACKMOUSEEVENT = std::mem::zeroed();
            t.cbSize = std::mem::size_of::<TRACKMOUSEEVENT>() as u32;
            t.dwFlags = TME_LEAVE;
            t.hwndTrack = s.hwnd;
            TrackMouseEvent(&mut t);
        }
        s.hover = h;
        rest_later();
        redraw();
    }
}

/// Bordes para estirar; cabecera y pie para mover.
unsafe fn hit_test(lp: LPARAM) -> u32 {
    let s = st();
    let (x, y) = point(lp);
    let mut p = POINT { x, y };
    ScreenToClient(s.hwnd, &mut p);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(s.hwnd, &mut rc);
    let e = px(EDGE);
    let list = s.rows > 0;
    let (l, r) = (!s.settings && p.x < e, !s.settings && p.x >= rc.right - e);
    let (t, b) = (list && p.y < e, list && p.y >= rc.bottom - e);
    match (l, r, t, b) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (.., true) => HTBOTTOM,
        _ if hit(p.x, p.y) != Hit::Nothing => HTCLIENT,
        _ if p.y < px(HEADER) || list && p.y >= rc.bottom - px(FOOTER) => HTCAPTION,
        _ => HTCLIENT,
    }
}

static EDIT_PROC: AtomicIsize = AtomicIsize::new(0);

/// Cuadro de texto de Windows más un texto guía cuando está vacío.
unsafe extern "system" fn edit_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let old: WNDPROC = std::mem::transmute(EDIT_PROC.load(Relaxed));
    let r = CallWindowProcW(old, h, m, wp, lp);
    if m == WM_PAINT && !ST.is_null() && GetWindowTextLengthW(h) == 0 {
        let s = st();
        let dc = GetDC(h);
        let f = SelectObject(dc, s.fonts[0]);
        SetTextColor(dc, s.pal.hint);
        SetBkMode(dc, TRANSPARENT as _);
        let guide = t("Busca programas, archivos, ajustes o haz una cuenta", "Search apps, files and settings, or do the math");
        let v: Vec<u16> = guide.encode_utf16().collect();
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(h, &mut rc);
        rc.left += px(3); // el cursor va justo antes
        DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut rc, DT_SINGLELINE | DT_END_ELLIPSIS);
        SelectObject(dc, f);
        ReleaseDC(h, dc);
    }
    r
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if ST.is_null() {
        return DefWindowProcW(h, m, wp, lp);
    }
    let s = st();
    match m {
        WM_PAINT => paint(),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            SetTextColor(wp as HDC, s.pal.text);
            SetBkColor(wp as HDC, s.pal.bg);
            return s.bg as LRESULT;
        }
        WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
            if GetWindowTextLengthW(s.edit) < 2 {
                InvalidateRect(s.edit, null(), 1); // aparece o desaparece el texto guía
            }
            if s.visible && !s.settings {
                rest_later();
                refresh(false);
            }
        }
        WM_APP_SHOW => {
            if wp == 0 && s.visible && s.fade.is_none() && GetForegroundWindow() == h {
                hide(); // el atajo otra vez = cerrar
            } else {
                if lp == 1 {
                    hook::close_start();
                }
                show(char::from_u32(wp as u32).filter(|_| wp != 0));
            }
        }
        WM_APP_CHAR => {
            SendMessageW(s.edit, WM_CHAR, wp, 0);
        }
        WM_APP_COMBO => panel::recorded(wp as i32),
        WM_APP_INDEX => {
            if s.visible && s.settings {
                if !s.disks.is_empty() {
                    s.disks = disk::list();
                }
                redraw();
            } else if s.visible {
                refresh(true);
            }
            rest_later();
        }
        WM_APP_ICON => {
            if let Some(i) = s.icons.iter_mut().find(|i| i.id as isize == lp && i.icon.is_none()) {
                i.icon = Some(if wp == 0 { null_mut() } else { CopyIcon(wp as HICON) });
                redraw();
            }
        }
        WM_COPYDATA => {
            let cd = &*(lp as *const COPYDATASTRUCT);
            if cd.dwData == 1 && !cd.lpData.is_null() {
                let text = std::slice::from_raw_parts(cd.lpData as *const u8, cd.cbData as usize);
                *APPS.write().unwrap() = helper::parse_apps(&String::from_utf8_lossy(text));
                s.apps_at = Some(Instant::now());
                PostMessageW(h, WM_APP_INDEX, 0, 0);
            }
            return 1;
        }
        WM_ACTIVATE => {
            if (wp & 0xFFFF) as u32 != WA_INACTIVE {
                focus();
            } else if s.visible && s.fade.is_none() {
                let kept = s.keep.is_some_and(|t| t.elapsed().as_secs() < 5);
                let recording = hook::RECORDING.swap(false, Relaxed);
                if cfg(config::OUTSIDE) == 1 && !kept && !recording {
                    leave(0, 120); // clic en otra parte
                }
                redraw();
            }
        }
        WM_TIMER if wp == T_REST => rest(),
        WM_TIMER if wp == T_FADE => fade_step(),
        WM_TIMER if wp == T_DISKS => {
            KillTimer(h, T_DISKS);
            disk::scan();
        }
        WM_DEVICECHANGE => {
            if wp as u32 == DBT_DEVICEQUERYREMOVE && lp != 0 {
                let d = &*(lp as *const DEV_BROADCAST_HANDLE);
                if d.dbch_devicetype == DBT_DEVTYP_HANDLE {
                    disk::eject(d.dbch_handle as isize);
                }
            }
            // Con calma: un disco recién conectado tarda en estar listo, y uno recién soltado, en irse.
            SetTimer(h, T_DISKS, 4000, None);
            return 1;
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = point(lp);
            click(x, y, m == WM_RBUTTONDOWN);
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lp);
            mouse_move(x, y);
        }
        WM_LBUTTONUP if s.grab.is_some() => {
            ReleaseCapture();
        }
        WM_CAPTURECHANGED if s.grab.take().is_some() => changed(),
        WM_MOUSELEAVE => {
            s.hover = Hit::Nothing;
            redraw();
        }
        WM_MOUSEWHEEL => {
            rest_later();
            stay();
            s.wheel -= (wp >> 16) as i16 as i32;
            let d = s.wheel / 40; // una muesca = 120 = 3 filas
            s.wheel %= 40;
            s.top = (s.top as i32 + d).clamp(0, s.items.len().saturating_sub(s.rows) as i32) as usize;
            redraw();
        }
        WM_NCHITTEST => return hit_test(lp) as LRESULT,
        WM_SETCURSOR if matches!((lp & 0xFFFF) as u32, HTCAPTION | HTCLIENT) && wp == h as usize => {
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            ScreenToClient(h, &mut p);
            let id = match hit(p.x, p.y) {
                _ if (lp & 0xFFFF) as u32 == HTCAPTION => IDC_SIZEALL,
                Hit::Nothing => IDC_ARROW,
                _ => IDC_HAND,
            };
            SetCursor(LoadCursorW(null_mut(), id));
            return 1;
        }
        WM_NCLBUTTONDOWN => {
            stay();
            return DefWindowProcW(h, m, wp, lp);
        }
        WM_ENTERSIZEMOVE => {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            s.drag = Some(r);
        }
        WM_EXITSIZEMOVE => {
            rest_later();
            dragged();
        }
        WM_SIZE => {
            let (cw, ch) = point(lp);
            fit_children(cw, ch);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: px(FIELDS[config::WIDTH].2), y: px(HEADER) };
            mm.ptMaxTrackSize = POINT { x: px(FIELDS[config::WIDTH].3), y: extra() + px(ROW) * FIELDS[config::ROWS].3 };
        }
        WM_DPICHANGED => {
            s.mon_dpi = (wp & 0xFFFF) as u32;
            set_look();
            layout();
        }
        WM_DISPLAYCHANGE => {
            set_monitor(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST));
            layout();
        }
        WM_CLOSE => hide(),
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn siglas_y_tipos() {
        assert!(initials_match(b"visual studio code", b"vsc"));
        assert!(initials_match(b"visual studio code", b"vs"));
        assert!(!initials_match(b"visual studio code", b"vc"));
        assert!(initials_match(b"adobe photoshop 2025", b"ap"));
        let f = |t: &str| tag(&item(Kind::File, t.into(), String::new(), String::new()));
        assert_eq!(f("setup.EXE"), "Programa");
        assert_eq!(f("informe.pdf"), "Archivo PDF");
        assert_eq!(f("Makefile"), "Archivo");
        assert_eq!(f(".gitignore"), "Archivo");
    }

    #[test]
    fn borrar_palabra() {
        let t: Vec<u16> = "hola que  tal ".encode_utf16().collect();
        assert_eq!(word_start(&t, t.len()), 10);
        assert_eq!(word_start(&t, 10), 5);
        assert_eq!(word_start(&t, 4), 0);
        assert_eq!(word_start(&t, 0), 0);
    }
}
