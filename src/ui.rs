//! Ventana: barra de búsqueda abajo al centro (donde abre Inicio) y lista de resultados.

use crate::index::{Query, Scratch, TopK};
use crate::wide::w;
use crate::{apps, hook, APPS, APPS_TIME, FAILED, PENDING, UI_HWND, VOLS};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetColorizationColor, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_SHOW: u32 = WM_APP + 1; // wparam: primera letra (0 = ninguna)
pub const WM_APP_CHAR: u32 = WM_APP + 2;
pub const WM_APP_INDEX: u32 = WM_APP + 3;
const T_TRIM: usize = 1;
const W: i32 = 680;
const HEADER: i32 = 56;
const ROW: i32 = 52;
const MAXROWS: usize = 8;

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const BG: u32 = rgb(32, 32, 32);
const SEL: u32 = rgb(50, 50, 50);
const TEXT: u32 = rgb(240, 240, 240);
const SUB: u32 = rgb(155, 155, 155);
const LINE: u32 = rgb(55, 55, 55);

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    App,
    Folder,
    File,
}

pub struct Item {
    pub kind: Kind,
    pub title: String,
    pub sub: String,
    pub target: String,
}

/// Apps primero (máx. 5), luego archivos y carpetas (máx. 30).
pub fn search(q: &str) -> Vec<Item> {
    let query = Query::parse(q);
    let mut items = Vec::new();
    {
        let apps = APPS.read().unwrap();
        let mut sc: Vec<(i32, usize)> =
            apps.iter().enumerate().filter_map(|(i, a)| query.score_text(&a.folded).map(|s| (s, i))).collect();
        sc.sort_by(|a, b| b.0.cmp(&a.0));
        for &(_, i) in sc.iter().take(5) {
            let a = &apps[i];
            items.push(Item { kind: Kind::App, title: a.name.clone(), sub: "Aplicación".into(), target: a.target.clone() });
        }
    }
    let vols = VOLS.read().unwrap();
    let mut top = TopK::new(30);
    let mut sc = Scratch::default();
    for (vi, v) in vols.iter().enumerate() {
        v.search(vi as u8, &query, &mut top, &mut sc);
    }
    let mut path = String::new();
    for (_, vi, r) in top.into_sorted() {
        let v = &vols[vi as usize];
        if !v.path(r, &mut path) {
            continue;
        }
        let cut = path.rfind('\\').unwrap_or(0);
        items.push(Item {
            kind: if v.is_dir(r as usize) { Kind::Folder } else { Kind::File },
            title: path[cut + 1..].to_string(),
            sub: path[..cut.max(2)].to_string(),
            target: path.clone(),
        });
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
    let h = px(HEADER) + if rows > 0 { px(8) + rows * px(ROW) } else if s.status.is_some() { px(44) } else { 0 };
    SetWindowPos(s.hwnd, HWND_TOPMOST, s.x, s.bottom - h, px(W), h, SWP_NOACTIVATE);
    InvalidateRect(s.hwnd, null(), 0);
}

fn open(target: &str, select: bool) {
    let args = if select { format!("/select,\"{target}\"") } else { format!("\"{target}\"") };
    // Lince corre como administrador; explorer.exe pasa la orden al Explorador ya abierto,
    // así lo que se abre NO hereda permisos de administrador.
    unsafe { ShellExecuteW(null_mut(), w("open").as_ptr(), w("explorer.exe").as_ptr(), w(&args).as_ptr(), null(), SW_SHOWNORMAL) };
}

unsafe fn activate(select: bool) {
    let s = st();
    let Some(it) = s.items.get(s.sel) else { return };
    let (target, select) = (it.target.clone(), select && it.kind != Kind::App);
    hide();
    open(&target, select);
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
    if !st().visible {
        return false;
    }
    let mods = GetKeyState(VK_CONTROL as i32) < 0 || GetKeyState(VK_SHIFT as i32) < 0;
    match vk {
        VK_ESCAPE => hide(),
        VK_RETURN => activate(mods),
        VK_DOWN => move_sel(1),
        VK_UP => move_sel(-1),
        VK_NEXT => move_sel(MAXROWS as i32),
        VK_PRIOR => move_sel(-(MAXROWS as i32)),
        _ => return false,
    }
    true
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
        let Some(it) = s.items.get(i) else { break };
        let y = y0 + px(4) + vi as i32 * px(ROW);
        if i == s.sel {
            fill(mdc, px(6), y, rc.right - px(6), y + px(ROW), SEL);
            fill(mdc, px(6), y + px(16), px(9), y + px(ROW) - px(16), s.accent);
        }
        let glyph = match it.kind {
            Kind::App => "\u{E71D}",
            Kind::Folder => "\u{E8B7}",
            Kind::File => "\u{E8A5}",
        };
        SelectObject(mdc, s.fonts[3]);
        SetTextColor(mdc, SUB);
        text(mdc, glyph, px(18), y, px(50), y + px(ROW), one | DT_VCENTER);
        SelectObject(mdc, s.fonts[1]);
        SetTextColor(mdc, TEXT);
        text(mdc, &it.title, px(52), y + px(7), rc.right - px(16), y + px(29), one | DT_END_ELLIPSIS);
        SelectObject(mdc, s.fonts[2]);
        SetTextColor(mdc, SUB);
        text(mdc, &it.sub, px(52), y + px(28), rc.right - px(16), y + px(47), one | DT_PATH_ELLIPSIS);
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
                activate(m == WM_RBUTTONDOWN); // clic derecho = abrir la carpeta que lo contiene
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
