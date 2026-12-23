//! Ventana: barra de búsqueda, lista de resultados y panel de configuración (la misma ventana).

use crate::config::{self, Config, CTRL, FIELDS, SHIFT};
use crate::fold::fold;
use crate::helper::{self, Helper};
use crate::index::{Query, Scratch, TopK};
use crate::panel::{self, Row};
use crate::settings::SETTINGS;
use crate::wide::w;
use crate::{calc, hook, ntfs, APPS, FAILED, PENDING, UI_HWND, VOLS};
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetColorizationColor, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData, COPYDATASTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_REPLACESEL, EM_SETSEL};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_SHOW: u32 = WM_APP + 1; // wparam: primera letra (0 = ninguna)
pub const WM_APP_CHAR: u32 = WM_APP + 2;
pub const WM_APP_INDEX: u32 = WM_APP + 3;
pub const WM_APP_COMBO: u32 = WM_APP + 4; // wparam: atajo pulsado mientras se graba
pub const WM_APP_ICON: u32 = WM_APP + 5; // wparam: icono; lparam: número de petición
/// Destino especial que abre el panel de configuración.
pub const OWN_SETTINGS: &str = "lince:";
const T_REST: usize = 1;
/// Sin usar la barra este tiempo: se cierra el ayudante y se devuelve la memoria.
const REST_MS: u32 = 15_000;

// Medidas a 96 ppp y tamaño 100 %.
const HEADER: i32 = 56;
const ROW: i32 = 52;
const GAP: i32 = 8;
const FOOTER: i32 = 30;
const STATUS: i32 = 44;
const TAG: i32 = 136;
const VALUE: i32 = 210;
const BUTTON: i32 = 40;
const EDGE: i32 = 6;

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}

struct Pal {
    bg: u32,
    sel: u32,
    text: u32,
    sub: u32,
    line: u32,
}
const DARK: Pal = Pal { bg: rgb(32, 32, 32), sel: rgb(50, 50, 50), text: rgb(240, 240, 240), sub: rgb(155, 155, 155), line: rgb(55, 55, 55) };
const LIGHT: Pal = Pal { bg: rgb(249, 249, 249), sel: rgb(232, 232, 232), text: rgb(28, 28, 28), sub: rgb(96, 96, 96), line: rgb(220, 220, 220) };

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
        Kind::Calc => "Calculadora".into(),
        Kind::App => "Aplicación".into(),
        Kind::Setting => "Configuración".into(),
        Kind::Folder => "Carpeta".into(),
        Kind::File => match ext(&it.title).map(|e| e.to_ascii_lowercase()) {
            Some(e) if e == "exe" || e == "com" => "Programa".into(),
            Some(e) if e == "msi" => "Instalador".into(),
            Some(e) if e == "lnk" || e == "url" => "Acceso directo".into(),
            Some(e) if e == "bat" || e == "cmd" || e == "ps1" => "Script".into(),
            Some(e) if e.len() <= 5 => format!("Archivo {}", e.to_ascii_uppercase()),
            _ => "Archivo".into(),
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
    let mut sc: Vec<(i32, usize)> = SETTINGS
        .iter()
        .enumerate()
        .filter_map(|(i, (name, keys, _))| query.score_text(&fold(&format!("{name} {keys}"))).map(|s| (s, i)))
        .collect();
    sc.sort_by(|a, b| b.0.cmp(&a.0));
    for &(_, i) in sc.iter().take(3) {
        let (name, _, target) = SETTINGS[i];
        if items.iter().any(|it| it.title == name) {
            continue; // ya salió como aplicación (Panel de control)
        }
        items.push(item(Kind::Setting, name.into(), String::new(), target.into()));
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

struct St {
    hwnd: HWND,
    edit: HWND,
    cfg: Config,
    mon_dpi: u32,
    dpi: i32, // ppp del monitor × tamaño elegido
    mi: MONITORINFO,
    fonts: [HFONT; 4], // entrada, título, subtítulo, iconos
    pal: &'static Pal,
    bg: HBRUSH,
    accent: u32,
    items: Vec<Item>,
    icons: Vec<Icon>,
    next_id: u32,
    helper: Option<Helper>,
    apps_at: Option<Instant>,
    status: Option<&'static str>,
    note: String, // aviso en el pie: "Abriendo…", "Ruta copiada"
    sel: usize,
    top: usize,
    rows: usize, // filas que caben ahora mismo
    visible: bool,
    settings: bool,
    disks: Vec<char>,
    armed: bool, // «Restablecer todo» espera la confirmación
    drag: Option<RECT>, // tamaño al empezar a mover o estirar
    clicked: i32,       // hora del último clic
    wheel: i32,         // giro de rueda sin gastar (los paneles táctiles lo dan a trocitos)
}

static mut ST: *mut St = null_mut();

fn st() -> &'static mut St {
    unsafe { &mut *ST }
}
fn px(v: i32) -> i32 {
    v * st().dpi / 96
}
/// a × b / c redondeando: sin esto la barra se correría un píxel cada vez que se guarda su sitio.
fn ratio(a: i32, b: i32, c: i32) -> i32 {
    (a * b + c / 2) / c.max(1)
}
fn cfg(i: usize) -> i32 {
    st().cfg.0[i]
}

unsafe fn font(face: &str, size: i32, weight: i32) -> HFONT {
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

/// Letras y colores según el monitor y la configuración.
unsafe fn set_look() {
    let s = st();
    for o in s.fonts.into_iter().chain([s.bg]) {
        if !o.is_null() {
            DeleteObject(o);
        }
    }
    s.dpi = s.mon_dpi as i32 * cfg(config::SCALE) / 100;
    let t = "Segoe UI Variable Text";
    s.fonts = [font(t, px(18), 400), font(t, px(15), 600), font(t, px(12), 400), font("Segoe Fluent Icons", px(17), 400)];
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
    hook::HOTKEY.store(cfg(config::SHOW), Relaxed);
    hook::START_TYPING.store(cfg(config::START) == 1, Relaxed);
    crate::set_skip(cfg(config::SKIP) as u32);
    set_look();
    layout();
}

unsafe fn changed() {
    apply();
    if !st().cfg.save() {
        note("No se pudo guardar la configuración: el cambio dura hasta cerrar Lince");
    }
}

unsafe fn note(t: &str) {
    let s = st();
    s.note = t.into();
    InvalidateRect(s.hwnd, null(), 0);
}

pub fn run(cfg: Config) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(null());
        let cls = w("LinceBuscador");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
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
        ST = Box::into_raw(Box::new(St {
            hwnd,
            edit,
            cfg,
            mon_dpi: 96,
            dpi: 96,
            mi: std::mem::zeroed(),
            fonts: [null_mut(); 4],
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
            settings: false,
            disks: Vec::new(),
            armed: false,
            drag: None,
            clicked: 0,
            wheel: 0,
        }));
        let round: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(hwnd, 33, &round as *const _ as _, 4);
        set_monitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY));
        apply();
        UI_HWND.store(hwnd as isize, Relaxed);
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
    SetTimer(st().hwnd, T_REST, REST_MS, None);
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
    let (mut dx, mut dy) = (96u32, 96u32);
    GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    if dx != s.mon_dpi {
        s.mon_dpi = dx;
        set_look();
    }
    s.mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(mon, &mut s.mi);
}

unsafe fn show(first: Option<char>) {
    let s = st();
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
    if s.settings {
        set_settings(false);
    }
    s.items = Vec::new();
    rest_later();
}

unsafe fn set_settings(on: bool) {
    let s = st();
    s.settings = on;
    s.armed = false;
    hook::RECORDING.store(false, Relaxed);
    s.items = Vec::new();
    s.status = None;
    s.note.clear();
    s.sel = 0;
    s.top = 0;
    ShowWindow(s.edit, if on { SW_HIDE } else { SW_SHOW });
    if on {
        s.disks = ntfs::ntfs_letters();
        layout();
    } else {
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
        Some("Indexando discos…")
    } else if FAILED.load(Relaxed) > 0 && VOLS.read().unwrap().is_empty() {
        Some("Sin acceso a los discos: Lince debe ejecutarse como administrador")
    } else {
        Some("Sin resultados")
    };
    let same = old.get(s.sel).filter(|_| keep).and_then(|o| s.items.iter().position(|i| i.target == o.target));
    s.sel = same.unwrap_or(0);
    if same.is_none() {
        s.top = 0;
    }
    s.note.clear();
    if s.icons.len() > 200 {
        clear_icons();
    }
    layout();
}

fn count() -> usize {
    let s = st();
    if s.settings { panel::count(&s.disks) } else { s.items.len() }
}

/// Alto de todo lo que no son filas.
fn extra() -> i32 {
    px(HEADER) + px(GAP) + px(FOOTER)
}

/// Coloca la ventana según el contenido y la configuración.
unsafe fn layout() {
    let s = st();
    if s.drag.is_some() {
        return;
    }
    let (area, mon) = (s.mi.rcWork, s.mi.rcMonitor);
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    // Barra de tareas auto-ocultable (área libre = pantalla entera): dejarle sitio.
    let bottom = match cfg(config::POS) {
        config::MANUAL => area.bottom,
        _ if area.bottom < mon.bottom => area.bottom - px(12),
        _ => mon.bottom - 80 * s.mon_dpi as i32 / 96,
    };
    let fit = ((bottom - area.top - extra()) / px(ROW)).max(1);
    let rows = cfg(config::ROWS).min(fit).min(count() as i32);
    let h = match rows {
        0 if s.status.is_some() => px(HEADER) + px(STATUS),
        0 => px(HEADER),
        _ => extra() + rows * px(ROW),
    };
    let wd = px(cfg(config::WIDTH)).min(aw);
    let (cx, y) = match cfg(config::POS) {
        0 => (5000, bottom),
        1 => (5000, area.top + ah / 4),
        2 => (5000, area.top + px(48)),
        _ => (cfg(config::X), area.top + ratio(ah, cfg(config::Y), 10000)),
    };
    let x = (area.left + ratio(aw, cx, 10000) - wd / 2).clamp(area.left, area.right - wd);
    let y = y.min(bottom - h).max(area.top); // si no cabe hacia abajo, crece hacia arriba
    let z = if cfg(config::TOPMOST) == 1 { HWND_TOPMOST } else { HWND_NOTOPMOST };
    SetWindowPos(s.hwnd, z, x, y, wd, h, SWP_NOACTIVATE);
    fit_children(wd, h);
    scroll_to_sel();
}

unsafe fn fit_children(wd: i32, h: i32) {
    let s = st();
    s.rows = ((h - extra()) / px(ROW)).max(0) as usize;
    let eh = px(26);
    SetWindowPos(s.edit, null_mut(), px(52), (px(HEADER) - eh) / 2, wd - px(52 + 8 + 2 * BUTTON), eh, SWP_NOZORDER | SWP_NOACTIVATE);
    InvalidateRect(s.hwnd, null(), 0);
}

unsafe fn scroll_to_sel() {
    let s = st();
    if s.sel < s.top {
        s.top = s.sel;
    } else if s.rows > 0 && s.sel >= s.top + s.rows {
        s.top = s.sel + 1 - s.rows;
    }
    s.top = s.top.min(count().saturating_sub(s.rows));
    InvalidateRect(s.hwnd, null(), 0);
}

unsafe fn select(i: usize) {
    let s = st();
    if i != s.sel {
        s.sel = i;
        s.armed = false;
        s.note.clear();
    }
    scroll_to_sel();
}

unsafe fn move_sel(d: i32) {
    if count() > 0 {
        select((st().sel as i32 + d).clamp(0, count() as i32 - 1) as usize);
    }
}

/// Mueve la ventana o cambia su tamaño con el ratón: guardar cómo quedó.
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

fn open(target: &str, select: bool) {
    let mut dir = [0u16; 260];
    // La carpeta de Windows se pregunta al sistema: las variables de entorno las puede cambiar cualquiera.
    let n = unsafe { GetWindowsDirectoryW(dir.as_mut_ptr(), 260) } as usize;
    let explorer = String::from_utf16_lossy(&dir[..n.min(260)]) + "\\explorer.exe";
    // Lince corre como administrador; explorer.exe pasa la orden al Explorador ya abierto,
    // así lo que se abre NO hereda permisos de administrador.
    unsafe { AllowSetForegroundWindow(u32::MAX) };
    let arg = if select { format!("/select,\"{target}\"") } else { format!("\"{target}\"") };
    let _ = std::process::Command::new(explorer).raw_arg(arg).spawn();
}

unsafe fn copy_text(t: &str) -> bool {
    let v = w(t);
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

unsafe fn copy_sel() {
    let s = st();
    if let Some(it) = s.items.get(s.sel) {
        let t = it.target.clone();
        note(&if copy_text(&t) { format!("Copiado: {t}") } else { "Otro programa tiene ocupado el portapapeles".into() });
    }
}

#[derive(PartialEq)]
enum How {
    Open,
    Folder,
    Admin,
}

unsafe fn activate(how: How) {
    let s = st();
    let Some(it) = s.items.get(s.sel) else { return };
    let (kind, title, target) = (it.kind, it.title.clone(), it.target.clone());
    if target == OWN_SETTINGS {
        return set_settings(true);
    }
    // La barra puede llevar un rato abierta: el Explorador abriría «Documentos» si ya no existe.
    if matches!(kind, Kind::File | Kind::Folder) && !std::path::Path::new(&target).exists() {
        return note(&format!("«{title}» ya no existe"));
    }
    match kind {
        Kind::Calc => copy_sel(),
        Kind::Folder | Kind::File if how == How::Folder => {
            open(&target, true);
            note(&format!("Mostrando «{title}» en su carpeta"));
        }
        _ if how == How::Admin => {
            if kind != Kind::App && !(kind == Kind::File && has_ext(&title, CAN_ADMIN)) {
                return note(&format!("«{title}» no es un programa: no se abre como administrador"));
            }
            AllowSetForegroundWindow(u32::MAX);
            ask(helper::RUN_ADMIN, 0, &target);
            note(&format!("Abriendo «{title}» como administrador…"));
        }
        _ => {
            open(&target, false);
            note(&format!("Abriendo «{title}»…"));
        }
    }
    if cfg(config::ONOPEN) == 1 {
        hide();
    }
}

/// Cambia el ajuste elegido. `d` = 0: Intro o clic.
unsafe fn edit_setting(d: i32) {
    let s = st();
    let r = panel::row(s.sel, &s.disks);
    s.note.clear();
    match r {
        Row::Combo(_) => {
            if d == 0 {
                hook::RECORDING.store(true, Relaxed);
                note("Pulsa las teclas del atajo nuevo · Esc cancela");
            }
        }
        Row::Reset => {
            if d == 0 && s.armed {
                s.armed = false;
                s.cfg = Config::default();
                changed();
                note("Todo como al principio");
            } else if d == 0 {
                s.armed = true;
                note("Pulsa otra vez para borrar todos tus ajustes");
            }
        }
        _ => {
            panel::change(r, &mut s.cfg, if d == 0 { 1 } else { d });
            changed();
        }
    }
}

unsafe fn recorded(combo: i32) {
    let s = st();
    if combo == VK_ESCAPE as i32 {
        hook::RECORDING.store(false, Relaxed);
        return note("");
    }
    let Row::Combo(i) = panel::row(s.sel, &s.disks) else { return };
    match panel::set_combo(&mut s.cfg, i, combo) {
        Ok(()) => {
            hook::RECORDING.store(false, Relaxed);
            note("Atajo guardado");
            changed();
        }
        Err(e) => note(&e), // sigue esperando otro
    }
}

/// Teclas (llegan al cuadro de texto; se atienden antes). true = atendida.
/// `held`: repetición por mantenerla pulsada; sirve para moverse, no para abrir lo mismo diez veces.
unsafe fn on_key(vk: u16, held: bool) -> bool {
    let s = st();
    rest_later();
    let combo = hook::mods(GetKeyState) | (vk & 0xFF) as i32;
    if held && (vk == VK_RETURN || s.cfg.0[config::OPEN..=config::CONFIG].contains(&combo) || (0x31..=0x39).contains(&vk) && combo & CTRL != 0) {
        return true;
    }
    if combo == cfg(config::CONFIG) {
        set_settings(!s.settings);
        return true;
    }
    match vk {
        VK_DOWN => move_sel(1),
        VK_UP => move_sel(-1),
        VK_TAB => move_sel(if combo & SHIFT != 0 { -1 } else { 1 }),
        VK_NEXT => move_sel(s.rows as i32),
        VK_PRIOR => move_sel(-(s.rows as i32)),
        _ if s.settings => match vk {
            VK_ESCAPE => set_settings(false),
            VK_LEFT => edit_setting(-1),
            VK_RIGHT => edit_setting(1),
            VK_RETURN | VK_SPACE => edit_setting(0),
            _ => return false,
        },
        _ if combo == cfg(config::OPEN) => activate(How::Open),
        _ if combo == cfg(config::FOLDER) => activate(How::Folder),
        _ if combo == cfg(config::ADMIN) => activate(How::Admin),
        _ if combo == cfg(config::COPY) => {
            // Con texto seleccionado copia el texto; si no, la ruta (o el resultado).
            let (mut a, mut b) = (0u32, 0u32);
            SendMessageW(s.edit, EM_GETSEL, &mut a as *mut _ as usize, &mut b as *mut _ as isize);
            if a != b {
                return false;
            }
            copy_sel();
        }
        VK_ESCAPE => hide(),
        VK_RETURN if combo & SHIFT != 0 => activate(How::Folder),
        VK_RETURN => activate(How::Open),
        // El cuadro de texto clásico no trae ni Ctrl+A ni Ctrl+Retroceso.
        0x41 if combo == CTRL | 0x41 => {
            SendMessageW(s.edit, EM_SETSEL, 0, -1);
        }
        VK_BACK if combo == CTRL | VK_BACK as i32 => delete_word(),
        // Ctrl+1…9: abrir esa fila directamente.
        0x31..=0x39 if combo & !0xFF == CTRL => {
            let i = s.top + (vk - 0x31) as usize;
            if i < s.items.len() && i < s.top + s.rows {
                select(i);
                activate(How::Open);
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

unsafe fn text(dc: HDC, t: &str, l: i32, top: i32, r: i32, b: i32, fmt: u32) {
    if t.is_empty() {
        return; // DrawTextW lee memoria inválida con el puntero de un Vec vacío
    }
    let v: Vec<u16> = t.encode_utf16().collect();
    let mut rc = RECT { left: l, top, right: r, bottom: b };
    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut rc, fmt | DT_SINGLELINE | DT_NOPREFIX);
}

unsafe fn fill(dc: HDC, l: i32, t: i32, r: i32, b: i32, color: u32) {
    let br = CreateSolidBrush(color);
    FillRect(dc, &RECT { left: l, top: t, right: r, bottom: b }, br);
    DeleteObject(br);
}

unsafe fn pen(dc: HDC, font: usize, color: u32) {
    SelectObject(dc, st().fonts[font]);
    SetTextColor(dc, color);
}

/// Título y, debajo, la explicación o la carpeta.
unsafe fn two_lines(dc: HDC, title: &str, sub: &str, l: i32, y: i32, r: i32, cut: u32) {
    let p = st().pal;
    pen(dc, 1, p.text);
    if sub.is_empty() {
        return text(dc, title, l, y, r, y + px(ROW), DT_VCENTER | DT_END_ELLIPSIS);
    }
    text(dc, title, l, y + px(7), r, y + px(29), DT_END_ELLIPSIS);
    pen(dc, 2, p.sub);
    text(dc, sub, l, y + px(28), r, y + px(47), cut);
}

unsafe fn paint() {
    let s = st();
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(s.hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(s.hwnd, &mut rc);
    let dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
    let old = SelectObject(dc, bmp);
    FillRect(dc, &rc, s.bg);
    SetBkMode(dc, TRANSPARENT as _);
    let (p, y0) = (s.pal, px(HEADER));
    pen(dc, 3, p.sub);
    text(dc, if s.settings { "\u{E713}" } else { "\u{E721}" }, px(18), 0, px(50), y0, DT_VCENTER);
    // Botones: configuración (o volver) y cerrar.
    let bx = rc.right - px(8 + BUTTON);
    text(dc, if s.settings { "\u{E72B}" } else { "\u{E713}" }, bx - px(BUTTON), 0, bx, y0, DT_VCENTER | DT_CENTER);
    text(dc, "\u{E711}", bx, 0, bx + px(BUTTON), y0, DT_VCENTER | DT_CENTER);
    if s.settings {
        pen(dc, 0, p.text);
        text(dc, "Configuración de Lince", px(52), 0, bx - px(BUTTON), y0, DT_VCENTER | DT_END_ELLIPSIS);
    }
    if rc.bottom > y0 {
        fill(dc, 0, y0, rc.right, y0 + 1, p.line);
    }
    if let Some(msg) = s.status {
        pen(dc, 2, p.sub);
        text(dc, msg, px(52), y0, rc.right - px(16), y0 + px(STATUS), DT_VCENTER | DT_END_ELLIPSIS);
    }
    for i in s.top..count().min(s.top + s.rows) {
        let y = y0 + px(GAP / 2) + (i - s.top) as i32 * px(ROW);
        if i == s.sel {
            fill(dc, px(6), y, rc.right - px(6), y + px(ROW), p.sel);
            fill(dc, px(6), y + px(16), px(9), y + px(ROW) - px(16), accent());
        }
        if s.settings {
            paint_setting(dc, i, y, rc.right);
        } else {
            paint_item(dc, i, y, rc.right);
        }
    }
    if s.rows > 0 && count() > 0 {
        // Marca de por dónde va la lista.
        let (n, rows, track) = (count() as i32, s.rows as i32, s.rows as i32 * px(ROW));
        if n > rows {
            let (t, len) = (track * s.top as i32 / n, (track * rows / n).max(px(16)));
            let t = y0 + px(GAP / 2) + t.min(track - len);
            fill(dc, rc.right - px(4), t, rc.right - px(2), t + len, p.sub);
        }
        let fy = rc.bottom - px(FOOTER);
        fill(dc, 0, fy, rc.right, fy + 1, p.line);
        let hint = if !s.note.is_empty() {
            s.note.clone()
        } else if s.settings {
            "↑ ↓ elegir · ← → cambiar · Intro editar · Esc volver".into()
        } else {
            let k = |i| config::combo_name(cfg(i));
            format!("Intro abrir · {} carpeta · {} administrador · {} copiar ruta", k(config::FOLDER), k(config::ADMIN), k(config::COPY))
        };
        pen(dc, 2, if s.note.is_empty() { p.sub } else { p.text });
        text(dc, &hint, px(16), fy, rc.right - px(16), rc.bottom, DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS);
    }
    BitBlt(hdc, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(s.hwnd, &ps);
}

unsafe fn paint_item(dc: HDC, i: usize, y: i32, right: i32) {
    let s = st();
    let (p, it) = (s.pal, &s.items[i]);
    match icon_of(it) {
        None => {}
        Some(h) if !h.is_null() => {
            let sz = px(32);
            DrawIconEx(dc, px(30) - sz / 2, y + (px(ROW) - sz) / 2, h, sz, sz, 0, null_mut(), DI_NORMAL);
        }
        _ => {
            let glyph = match it.kind {
                Kind::Calc => "\u{E8EF}",
                Kind::Setting => "\u{E713}",
                Kind::App => "\u{E71D}",
                Kind::Folder => "\u{E8B7}",
                Kind::File => "\u{E8A5}",
            };
            pen(dc, 3, if it.kind == Kind::Calc || it.kind == Kind::Setting { accent() } else { p.sub });
            text(dc, glyph, px(14), y, px(46), y + px(ROW), DT_VCENTER | DT_CENTER);
        }
    }
    let r = right - px(16);
    pen(dc, 2, p.sub);
    text(dc, &tag(it), r - px(TAG), y, r - px(18), y + px(ROW), DT_VCENTER | DT_RIGHT);
    if i - s.top < 9 {
        // Número para Ctrl+1…9.
        text(dc, &(i - s.top + 1).to_string(), r - px(14), y, r, y + px(ROW), DT_VCENTER | DT_RIGHT);
    }
    two_lines(dc, &it.title, &it.sub, px(58), y, r - px(TAG), DT_PATH_ELLIPSIS);
}

unsafe fn paint_setting(dc: HDC, i: usize, y: i32, right: i32) {
    let s = st();
    let (p, r) = (s.pal, panel::row(i, &s.disks));
    let (title, sub, value) = panel::texts(r, &s.cfg);
    let (l, rr) = (right - px(16 + VALUE), right - px(16));
    let recording = i == s.sel && hook::RECORDING.load(Relaxed);
    pen(dc, 1, if recording { accent() } else { p.text });
    text(dc, if recording { "Pulsa las teclas…" } else { &value }, l, y, rr, y + px(ROW), DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS);
    if matches!(r, Row::Preset | Row::Field(_)) && !panel::is_toggle(r) {
        pen(dc, 3, p.sub);
        text(dc, "\u{E76B}", l, y, l + px(24), y + px(ROW), DT_VCENTER);
        text(dc, "\u{E76C}", rr - px(24), y, rr, y + px(ROW), DT_VCENTER | DT_RIGHT);
    }
    two_lines(dc, &title, sub, px(20), y, l - px(8), DT_END_ELLIPSIS);
}

/// Color de acento de Windows, o el gris del texto si no se distinguiría del fondo.
fn accent() -> u32 {
    let s = st();
    let light = |c: u32| ((c & 255) * 3 + (c >> 8 & 255) * 6 + (c >> 16 & 255)) as i32 / 10;
    if (light(s.accent) - light(s.pal.bg)).abs() < 70 { s.pal.sub } else { s.accent }
}

fn point(lp: LPARAM) -> (i32, i32) {
    (lp as i16 as i32, (lp >> 16) as i16 as i32)
}

unsafe fn click(x: i32, y: i32, right_button: bool) {
    let s = st();
    rest_later();
    if hook::RECORDING.swap(false, Relaxed) {
        note("");
    }
    // Doble clic por costumbre: el segundo no cuenta (salvo para subir y bajar valores).
    let now = GetMessageTime();
    let double = now.wrapping_sub(std::mem::replace(&mut s.clicked, now)) < GetDoubleClickTime() as i32;
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(s.hwnd, &mut rc);
    if y < px(HEADER) {
        if double {
            return;
        }
        let from_right = rc.right - px(8) - x;
        if right_button {
        } else if from_right < px(BUTTON) {
            hide();
        } else if from_right < px(2 * BUTTON) {
            set_settings(!s.settings);
        }
        return;
    }
    let vi = (y - px(HEADER) - px(GAP / 2)).max(0) as usize / px(ROW) as usize;
    if vi >= s.rows || s.top + vi >= count() {
        return;
    }
    select(s.top + vi);
    if double && (!s.settings || s.armed) {
        return;
    }
    if !s.settings {
        // clic derecho = abrir la carpeta que lo contiene
        return activate(if right_button { How::Folder } else { How::Open });
    }
    let r = panel::row(s.sel, &s.disks);
    let left = rc.right - px(16 + VALUE);
    if right_button {
    } else if matches!(r, Row::Combo(_) | Row::Reset) || panel::is_toggle(r) {
        edit_setting(0);
    } else if x >= left {
        edit_setting(if x < left + px(VALUE / 2) { -1 } else { 1 });
    }
}

/// Bordes para estirar; cabecera y pie para mover.
unsafe fn hit_test(lp: LPARAM) -> u32 {
    let (x, y) = point(lp);
    let mut p = POINT { x, y };
    ScreenToClient(st().hwnd, &mut p);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(st().hwnd, &mut rc);
    let e = px(EDGE);
    let list = st().rows > 0;
    let (l, r) = (p.x < e, p.x >= rc.right - e);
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
        _ if p.y < px(HEADER) && p.x < rc.right - px(8 + 2 * BUTTON) => HTCAPTION,
        _ if list && p.y >= rc.bottom - px(FOOTER) => HTCAPTION,
        _ => HTCLIENT,
    }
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
            if s.visible && !s.settings {
                rest_later();
                refresh(false);
            }
        }
        WM_APP_SHOW => {
            if wp == 0 && s.visible && GetForegroundWindow() == h {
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
        WM_APP_COMBO => recorded(wp as i32),
        WM_APP_INDEX => {
            if s.visible && !s.settings {
                refresh(true);
            }
            rest_later();
        }
        WM_APP_ICON => {
            if let Some(i) = s.icons.iter_mut().find(|i| i.id as isize == lp && i.icon.is_none()) {
                i.icon = Some(if wp == 0 { null_mut() } else { CopyIcon(wp as HICON) });
                InvalidateRect(h, null(), 0);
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
            } else {
                hook::RECORDING.store(false, Relaxed);
                if cfg(config::OUTSIDE) == 1 {
                    hide();
                }
            }
        }
        WM_TIMER if wp == T_REST => rest(),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = point(lp);
            click(x, y, m == WM_RBUTTONDOWN);
        }
        WM_MOUSEWHEEL => {
            rest_later();
            s.wheel -= (wp >> 16) as i16 as i32;
            let d = s.wheel / 40; // una muesca = 120 = 3 filas
            s.wheel %= 40;
            s.top = (s.top as i32 + d).clamp(0, count().saturating_sub(s.rows) as i32) as usize;
            InvalidateRect(h, null(), 0);
        }
        WM_NCHITTEST => return hit_test(lp) as LRESULT,
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCAPTION => {
            SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
            return 1;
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
