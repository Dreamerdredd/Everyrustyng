//! Ventana: barra de búsqueda abajo al centro (donde abre Inicio) y lista de resultados.

use crate::fold::fold;
use crate::index::{Query, Scratch, TopK};
use crate::settings::SETTINGS;
use crate::wide::w;
use crate::{apps, calc, hook, APPS, APPS_TIME, FAILED, PENDING, UI_HWND, VOLS};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetColorizationColor, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Controls::EM_GETSEL;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, SHParseDisplayName, ShellExecuteW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL,
    SHGFI_USEFILEATTRIBUTES,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_SHOW: u32 = WM_APP + 1; // wparam: primera letra (0 = ninguna)
pub const WM_APP_CHAR: u32 = WM_APP + 2;
pub const WM_APP_INDEX: u32 = WM_APP + 3;
const T_TRIM: usize = 1;
const W: i32 = 680;
const HEADER: i32 = 56;
const ROW: i32 = 52;
const FOOTER: i32 = 30;
const TAG: i32 = 118;
const MAXROWS: usize = 8;
const HINT: &str = "Intro abrir · Ctrl+Intro carpeta · Ctrl+Mayús+Intro administrador · Ctrl+C copiar ruta";

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const BG: u32 = rgb(32, 32, 32);
const SEL: u32 = rgb(50, 50, 50);
const TEXT: u32 = rgb(240, 240, 240);
const SUB: u32 = rgb(155, 155, 155);
const LINE: u32 = rgb(55, 55, 55);

/// Extensiones cuyo icono es propio de cada archivo (se lee del archivo, no del tipo).
const OWN_ICON: &[&str] = &["exe", "lnk", "ico", "url", "com", "msi", "cpl", "scr", "appref-ms"];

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
    icon: HICON,
    loaded: bool,
}

impl Drop for Item {
    fn drop(&mut self) {
        if !self.icon.is_null() {
            unsafe { DestroyIcon(self.icon) };
        }
    }
}

fn item(kind: Kind, title: String, sub: String, target: String) -> Item {
    Item { kind, title, sub, target, icon: null_mut(), loaded: false }
}

fn ext(name: &str) -> Option<&str> {
    name.rfind('.').filter(|&p| p > 0).map(|p| &name[p + 1..])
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
        items.push(item(Kind::Setting, name.into(), String::new(), target.into()));
    }
    let vols = VOLS.read().unwrap();
    let mut top = TopK::new(30);
    let mut scr = Scratch::default();
    for (vi, v) in vols.iter().enumerate() {
        v.search(vi as u8, &query, &mut top, &mut scr);
    }
    let mut path = String::new();
    for (_, vi, r) in top.into_sorted() {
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

struct St {
    hwnd: HWND,
    edit: HWND,
    dpi: u32,
    fonts: [HFONT; 4], // entrada, título, subtítulo, iconos
    bg: HBRUSH,
    accent: u32,
    items: Vec<Item>,
    status: Option<&'static str>,
    sel: usize,
    top: usize,
    visible: bool,
    x: i32,
    bottom: i32,
}

static mut ST: *mut St = null_mut();

fn st() -> &'static mut St {
    unsafe { &mut *ST }
}
fn px(v: i32) -> i32 {
    v * st().dpi as i32 / 96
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

unsafe fn set_dpi(s: &mut St, dpi: u32) {
    for f in s.fonts {
        if !f.is_null() {
            DeleteObject(f);
        }
    }
    s.dpi = dpi;
    let t = "Segoe UI Variable Text";
    s.fonts = [font(t, px(18), 400), font(t, px(15), 600), font(t, px(12), 400), font("Segoe Fluent Icons", px(17), 400)];
    SendMessageW(s.edit, WM_SETFONT, s.fonts[0] as usize, 0);
    SetWindowPos(s.edit, null_mut(), px(52), (px(HEADER) - px(26)) / 2, px(W - 68), px(26), SWP_NOZORDER | SWP_NOACTIVATE);
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _); // los iconos del shell lo necesitan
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
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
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
        let mut argb = 0u32;
        let mut opaque = 0;
        DwmGetColorizationColor(&mut argb, &mut opaque);
        ST = Box::into_raw(Box::new(St {
            hwnd,
            edit,
            dpi: 96,
            fonts: [null_mut(); 4],
            bg: CreateSolidBrush(BG),
            accent: rgb((argb >> 16) & 255, (argb >> 8) & 255, argb & 255),
            items: Vec::new(),
            status: None,
            sel: 0,
            top: 0,
            visible: false,
            x: 0,
            bottom: 0,
        }));
        set_dpi(st(), GetDpiForWindow(hwnd).max(96));
        let on: i32 = 1;
        let round: i32 = 2; // DWMWCP_ROUND
        let border: u32 = rgb(60, 60, 60);
        DwmSetWindowAttribute(hwnd, 20, &on as *const _ as _, 4); // modo oscuro
        DwmSetWindowAttribute(hwnd, 33, &round as *const _ as _, 4); // esquinas redondeadas
        DwmSetWindowAttribute(hwnd, 34, &border as *const _ as _, 4); // color del borde
        UI_HWND.store(hwnd as isize, Relaxed);
        hook::start();
        refresh_apps_if_stale();

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if m.message == WM_KEYDOWN && on_key(m.wParam as u16) {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn refresh_apps_if_stale() {
    let mut t = APPS_TIME.lock().unwrap();
    if t.map_or(true, |t| t.elapsed().as_secs() > 600) {
        *t = Some(Instant::now());
        std::thread::spawn(|| {
            let a = apps::enumerate();
            *APPS.write().unwrap() = a;
            crate::ntfs::notify_ui(); // vaciar memoria también tras cargar la shell
        });
    }
}

unsafe fn show(first: Option<char>) {
    let s = st();
    KillTimer(s.hwnd, T_TRIM);
    if !s.visible {
        SetWindowTextW(s.edit, w("").as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        if dx != s.dpi {
            set_dpi(s, dx);
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        s.x = mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - px(W)) / 2;
        // Barra auto-ocultable (zona de trabajo = pantalla entera): dejar sitio a la barra de tareas.
        s.bottom = if mi.rcWork.bottom < mi.rcMonitor.bottom { mi.rcWork.bottom - px(12) } else { mi.rcMonitor.bottom - px(80) };
        refresh();
        ShowWindow(s.hwnd, SW_SHOW);
        s.visible = true;
        refresh_apps_if_stale();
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
    SetFocus(s.edit);
    if let Some(c) = first {
        SendMessageW(s.edit, WM_CHAR, c as usize, 0);
    }
}

unsafe fn hide() {
    let s = st();
    if !s.visible {
        return;
    }
    s.visible = false;
    ShowWindow(s.hwnd, SW_HIDE);
    s.items = Vec::new();
    SetTimer(s.hwnd, T_TRIM, 15_000, None);
}

unsafe fn refresh() {
    let s = st();
    let mut buf = [0u16; 512];
    let n = GetWindowTextW(s.edit, buf.as_mut_ptr(), 512) as usize;
    let q = String::from_utf16_lossy(&buf[..n]);
    s.items = if q.trim().is_empty() { Vec::new() } else { search(&q) };
    s.status = if q.trim().is_empty() || !s.items.is_empty() {
        None
    } else if PENDING.load(Relaxed) > 0 {
        Some("Indexando discos…")
    } else if FAILED.load(Relaxed) > 0 && VOLS.read().unwrap().is_empty() {
        Some("Sin acceso a los discos: Lince debe ejecutarse como administrador")
    } else {
        Some("Sin resultados")
    };
    s.sel = 0;
    s.top = 0;
    let rows = s.items.len().min(MAXROWS) as i32;
    let h = px(HEADER)
        + if rows > 0 { px(8) + rows * px(ROW) + px(FOOTER) } else if s.status.is_some() { px(44) } else { 0 };
    SetWindowPos(s.hwnd, HWND_TOPMOST, s.x, s.bottom - h, px(W), h, SWP_NOACTIVATE);
    InvalidateRect(s.hwnd, null(), 0);
}

fn open(target: &str, select: bool) {
    let args = if select { format!("/select,\"{target}\"") } else { format!("\"{target}\"") };
    // Lince corre como administrador; explorer.exe pasa la orden al Explorador ya abierto,
    // así lo que se abre NO hereda permisos de administrador.
    unsafe { ShellExecuteW(null_mut(), w("open").as_ptr(), w("explorer.exe").as_ptr(), w(&args).as_ptr(), null(), SW_SHOWNORMAL) };
}

unsafe fn copy_text(t: &str) {
    let v: Vec<u16> = t.encode_utf16().chain(Some(0)).collect();
    if OpenClipboard(st().hwnd) == 0 {
        return;
    }
    EmptyClipboard();
    let h = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2);
    if !h.is_null() {
        let p = GlobalLock(h) as *mut u16;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
            GlobalUnlock(h);
            SetClipboardData(13, h as _); // CF_UNICODETEXT; el portapapeles se queda con la memoria
        }
    }
    CloseClipboard();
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
    let (kind, target) = (it.kind, it.target.clone());
    hide();
    match kind {
        Kind::Calc => copy_text(&target),
        Kind::App | Kind::File if how == How::Admin => {
            ShellExecuteW(null_mut(), w("runas").as_ptr(), w(&target).as_ptr(), null(), null(), SW_SHOWNORMAL);
        }
        Kind::Folder | Kind::File if how == How::Folder => open(&target, true),
        _ => open(&target, false),
    }
}

unsafe fn move_sel(d: i32) {
    let s = st();
    if s.items.is_empty() {
        return;
    }
    s.sel = (s.sel as i32 + d).clamp(0, s.items.len() as i32 - 1) as usize;
    if s.sel < s.top {
        s.top = s.sel;
    } else if s.sel >= s.top + MAXROWS {
        s.top = s.sel + 1 - MAXROWS;
    }
    InvalidateRect(s.hwnd, null(), 0);
}

/// Teclas de navegación (llegan al cuadro de texto; se atienden antes).
unsafe fn on_key(vk: u16) -> bool {
    let s = st();
    if !s.visible {
        return false;
    }
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    match vk {
        VK_ESCAPE => hide(),
        VK_RETURN if ctrl && shift => activate(How::Admin),
        VK_RETURN if ctrl || shift => activate(How::Folder),
        VK_RETURN => activate(How::Open),
        VK_DOWN => move_sel(1),
        VK_UP => move_sel(-1),
        VK_NEXT => move_sel(MAXROWS as i32),
        VK_PRIOR => move_sel(-(MAXROWS as i32)),
        0x43 if ctrl => {
            // Ctrl+C: con texto seleccionado copia el texto; si no, la ruta (o el resultado).
            let (mut a, mut b) = (0u32, 0u32);
            SendMessageW(s.edit, EM_GETSEL, &mut a as *mut _ as usize, &mut b as *mut _ as isize);
            let Some(it) = s.items.get(s.sel).filter(|_| a == b) else { return false };
            let t = it.target.clone();
            copy_text(&t);
        }
        _ => return false,
    }
    true
}

/// Icono que el propio programa, carpeta o tipo de archivo trae (el mismo que muestra el Explorador).
/// Carga perezosa: solo filas visibles.
unsafe fn icon_of(it: &Item) -> HICON {
    let mut sfi: SHFILEINFOW = std::mem::zeroed();
    let sz = std::mem::size_of::<SHFILEINFOW>() as u32;
    let flags = SHGFI_ICON | SHGFI_LARGEICON;
    let r = match it.kind {
        Kind::App => {
            let mut pidl: *mut ITEMIDLIST = null_mut();
            if SHParseDisplayName(w(&it.target).as_ptr(), null_mut(), &mut pidl, 0, null_mut()) < 0 {
                return null_mut();
            }
            let r = SHGetFileInfoW(pidl as *const u16, 0, &mut sfi, sz, flags | SHGFI_PIDL);
            CoTaskMemFree(pidl as _);
            r
        }
        Kind::Folder => SHGetFileInfoW(w(&it.target).as_ptr(), 0, &mut sfi, sz, flags),
        Kind::File => {
            let own = ext(&it.title).is_some_and(|e| OWN_ICON.iter().any(|o| e.eq_ignore_ascii_case(o)));
            // El resto de archivos: icono por tipo, sin tocar el disco.
            let f = if own { flags } else { flags | SHGFI_USEFILEATTRIBUTES };
            SHGetFileInfoW(w(&it.target).as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut sfi, sz, f)
        }
        _ => return null_mut(),
    };
    if r == 0 { null_mut() } else { sfi.hIcon }
}

unsafe fn text(dc: HDC, t: &str, l: i32, top: i32, r: i32, b: i32, fmt: u32) {
    let v: Vec<u16> = t.encode_utf16().collect();
    let mut rc = RECT { left: l, top, right: r, bottom: b };
    DrawTextW(dc, v.as_ptr(), v.len() as i32, &mut rc, fmt);
}

unsafe fn fill(dc: HDC, l: i32, t: i32, r: i32, b: i32, color: u32) {
    let br = CreateSolidBrush(color);
    FillRect(dc, &RECT { left: l, top: t, right: r, bottom: b }, br);
    DeleteObject(br);
}

unsafe fn paint() {
    let s = st();
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(s.hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(s.hwnd, &mut rc);
    let mdc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
    let old = SelectObject(mdc, bmp);
    FillRect(mdc, &rc, s.bg);
    SetBkMode(mdc, TRANSPARENT as _);
    let one = DT_SINGLELINE | DT_NOPREFIX;
    SelectObject(mdc, s.fonts[3]);
    SetTextColor(mdc, SUB);
    text(mdc, "\u{E721}", px(18), 0, px(50), px(HEADER), one | DT_VCENTER);
    let y0 = px(HEADER);
    if !s.items.is_empty() || s.status.is_some() {
        fill(mdc, 0, y0, rc.right, y0 + 1, LINE);
    }
    if let Some(msg) = s.status {
        SelectObject(mdc, s.fonts[2]);
        text(mdc, msg, px(52), y0, rc.right - px(16), y0 + px(44), one | DT_VCENTER);
    }
    for vi in 0..s.items.len().min(MAXROWS) {
        let i = s.top + vi;
        if i >= s.items.len() {
            break;
        }
        if !s.items[i].loaded {
            s.items[i].icon = icon_of(&s.items[i]);
            s.items[i].loaded = true;
        }
        let it = &s.items[i];
        let y = y0 + px(4) + vi as i32 * px(ROW);
        if i == s.sel {
            fill(mdc, px(6), y, rc.right - px(6), y + px(ROW), SEL);
            fill(mdc, px(6), y + px(16), px(9), y + px(ROW) - px(16), s.accent);
        }
        if !it.icon.is_null() {
            let sz = px(32);
            DrawIconEx(mdc, px(30) - sz / 2, y + (px(ROW) - sz) / 2, it.icon, sz, sz, 0, null_mut(), DI_NORMAL);
        } else {
            let glyph = match it.kind {
                Kind::Calc => "\u{E8EF}",
                Kind::Setting => "\u{E713}",
                Kind::App => "\u{E71D}",
                Kind::Folder => "\u{E8B7}",
                Kind::File => "\u{E8A5}",
            };
            SelectObject(mdc, s.fonts[3]);
            SetTextColor(mdc, if it.kind == Kind::Calc || it.kind == Kind::Setting { s.accent } else { SUB });
            text(mdc, glyph, px(14), y, px(46), y + px(ROW), one | DT_VCENTER | DT_CENTER);
        }
        let right = rc.right - px(16);
        SelectObject(mdc, s.fonts[2]);
        SetTextColor(mdc, SUB);
        text(mdc, &tag(it), right - px(TAG), y, right, y + px(ROW), one | DT_VCENTER | DT_RIGHT);
        SelectObject(mdc, s.fonts[1]);
        SetTextColor(mdc, TEXT);
        if it.sub.is_empty() {
            text(mdc, &it.title, px(58), y, right - px(TAG), y + px(ROW), one | DT_VCENTER | DT_END_ELLIPSIS);
        } else {
            text(mdc, &it.title, px(58), y + px(7), right - px(TAG), y + px(29), one | DT_END_ELLIPSIS);
            SelectObject(mdc, s.fonts[2]);
            SetTextColor(mdc, SUB);
            text(mdc, &it.sub, px(58), y + px(28), right - px(TAG), y + px(47), one | DT_PATH_ELLIPSIS);
        }
    }
    if !s.items.is_empty() {
        let fy = rc.bottom - px(FOOTER);
        fill(mdc, 0, fy, rc.right, fy + 1, LINE);
        SelectObject(mdc, s.fonts[2]);
        SetTextColor(mdc, SUB);
        text(mdc, HINT, px(16), fy, rc.right - px(16), rc.bottom, one | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS);
    }
    BitBlt(hdc, 0, 0, rc.right, rc.bottom, mdc, 0, 0, SRCCOPY);
    SelectObject(mdc, old);
    DeleteObject(bmp);
    DeleteDC(mdc);
    EndPaint(s.hwnd, &ps);
}

fn row_at(lp: LPARAM) -> Option<usize> {
    let s = st();
    let y = ((lp >> 16) & 0xFFFF) as i16 as i32 - px(HEADER) - px(4);
    if y < 0 {
        return None;
    }
    let vi = (y / px(ROW)) as usize;
    (vi < MAXROWS && s.top + vi < s.items.len()).then_some(s.top + vi)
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
            SetTextColor(wp as HDC, TEXT);
            SetBkColor(wp as HDC, BG);
            return s.bg as LRESULT;
        }
        WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => refresh(),
        WM_APP_SHOW => {
            if wp == 0 && s.visible {
                hide(); // Win+S otra vez = cerrar
            } else {
                show(char::from_u32(wp as u32).filter(|_| wp != 0));
            }
        }
        WM_APP_CHAR => {
            SendMessageW(s.edit, WM_CHAR, wp, 0);
        }
        WM_APP_INDEX => {
            if s.visible {
                refresh();
            } else {
                SetTimer(h, T_TRIM, 5_000, None);
            }
        }
        WM_ACTIVATE if (wp & 0xFFFF) as u32 == WA_INACTIVE => hide(),
        WM_TIMER if wp == T_TRIM => {
            KillTimer(h, T_TRIM);
            if !s.visible {
                crate::trim();
            }
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            if let Some(i) = row_at(lp) {
                s.sel = i;
                // clic derecho = abrir la carpeta que lo contiene
                activate(if m == WM_RBUTTONDOWN { How::Folder } else { How::Open });
            }
        }
        WM_DPICHANGED => {
            set_dpi(s, (wp & 0xFFFF) as u32);
            refresh();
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
}
