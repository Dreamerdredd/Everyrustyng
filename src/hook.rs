//! Teclado global: el atajo de mostrar (Win+S) y escribir con el menú Inicio abierto.
//! Corre en su propio hilo para que la interfaz nunca retrase el teclado.

use crate::config::{ALT, CTRL, SHIFT, WIN};
use crate::ui::{WM_APP_CHAR, WM_APP_COMBO, WM_APP_SHOW};
use crate::UI_HWND;
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Atajo que muestra la barra (tecla + modificadores).
pub static HOTKEY: AtomicI32 = AtomicI32::new(0);
/// ¿Escribir con Inicio abierto abre Lince?
pub static START_TYPING: AtomicBool = AtomicBool::new(false);
/// Configuración está esperando un atajo nuevo.
pub static RECORDING: AtomicBool = AtomicBool::new(false);
/// Tecla que nos tragamos al bajar: hay que tragarse también su subida.
static EAT_UP: AtomicU32 = AtomicU32::new(0);
static CAPTURE_UNTIL: AtomicU64 = AtomicU64::new(0);
const MASK_VK: u16 = 0xE8;

thread_local! {
    static FG: Cell<(isize, bool)> = const { Cell::new((0, false)) };
}

pub fn start() {
    let run = || unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), GetModuleHandleW(null()), 0);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {}
    };
    std::thread::spawn(run);
}

/// Tecla sin uso (0xE8): evita que Inicio se abra al soltar Win y nos deja tomar el primer plano.
pub fn send_mask() {
    tap(MASK_VK);
}

/// Cierra el menú Inicio (Esc) y espera a que se quite: si no, se queda abierto tapando la barra.
pub fn close_start() {
    let start = unsafe { GetForegroundWindow() };
    tap(VK_ESCAPE);
    for _ in 0..40 {
        if unsafe { GetForegroundWindow() } != start {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn tap(vk: VIRTUAL_KEY) {
    unsafe {
        let mut i: [INPUT; 2] = std::mem::zeroed();
        i[0].r#type = INPUT_KEYBOARD;
        i[0].Anonymous.ki.wVk = vk;
        i[1] = i[0];
        i[1].Anonymous.ki.dwFlags = KEYEVENTF_KEYUP;
        SendInput(2, i.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

fn post(msg: u32, wp: usize, lp: isize) {
    unsafe { PostMessageW(UI_HWND.load(Relaxed) as HWND, msg, wp, lp) };
}

/// Modificadores pulsados según `state` (GetAsyncKeyState aquí, GetKeyState en la ventana).
pub fn mods(state: unsafe extern "system" fn(i32) -> i16) -> i32 {
    let on = |vk: VIRTUAL_KEY, m: i32| if unsafe { state(vk as i32) } < 0 { m } else { 0 };
    on(VK_CONTROL, CTRL) | on(VK_SHIFT, SHIFT) | on(VK_MENU, ALT) | on(VK_LWIN, WIN) | on(VK_RWIN, WIN)
}

pub fn is_modifier(vk: u32) -> bool {
    matches!(vk, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xA5)
}

unsafe fn is_start_menu(fg: HWND) -> bool {
    let (h, r) = FG.get();
    if h == fg as isize {
        return r;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(fg, &mut pid);
    let mut res = false;
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if !p.is_null() {
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        if QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n) != 0 {
            let s = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
            res = s.ends_with("\\startmenuexperiencehost.exe");
        }
        CloseHandle(p);
    }
    FG.set((fg as isize, res));
    res
}

unsafe fn to_char(kb: &KBDLLHOOKSTRUCT, shift: bool, fg: HWND) -> Option<char> {
    let mut st = [0u8; 256];
    if shift {
        st[VK_SHIFT as usize] = 0x80;
    }
    if GetKeyState(VK_CAPITAL as i32) & 1 != 0 {
        st[VK_CAPITAL as usize] = 1;
    }
    let hkl = GetKeyboardLayout(GetWindowThreadProcessId(fg, null_mut()));
    let mut buf = [0u16; 8];
    // flag 4: no altera el estado del teclado (teclas muertas de la app de destino).
    let n = ToUnicodeEx(kb.vkCode, kb.scanCode, st.as_ptr(), buf.as_mut_ptr(), 8, 4, hkl);
    if n == 1 && buf[0] >= 0x20 && buf[0] != 0x7f {
        char::from_u32(buf[0] as u32)
    } else {
        None
    }
}

/// true = tragarse la tecla.
unsafe fn handle(kb: &KBDLLHOOKSTRUCT, msg: u32) -> bool {
    let vk = kb.vkCode;
    if msg != WM_KEYDOWN && msg != WM_SYSKEYDOWN {
        return vk != 0 && EAT_UP.compare_exchange(vk, 0, Relaxed, Relaxed).is_ok();
    }
    if is_modifier(vk) {
        return false;
    }
    let m = mods(GetAsyncKeyState);
    let combo = m | (vk & 0xFF) as i32;
    let fg = GetForegroundWindow();
    let ours = fg as isize == UI_HWND.load(Relaxed);
    if ours && RECORDING.load(Relaxed) {
        if m & WIN != 0 {
            send_mask();
        }
        EAT_UP.store(vk, Relaxed);
        post(WM_APP_COMBO, combo as usize, 0);
        return true;
    }
    if combo == HOTKEY.load(Relaxed) {
        // Mantenerla pulsada repite el aviso: solo cuenta la primera vez.
        if EAT_UP.swap(vk, Relaxed) != vk {
            send_mask();
            post(WM_APP_SHOW, 0, 0);
        }
        return true;
    }
    if m & !SHIFT != 0 || !START_TYPING.load(Relaxed) {
        return false;
    }
    if ours {
        CAPTURE_UNTIL.store(0, Relaxed);
        return false;
    }
    let now = GetTickCount64();
    let capturing = CAPTURE_UNTIL.load(Relaxed) > now;
    if !capturing && !is_start_menu(fg) {
        return false;
    }
    if capturing && vk == VK_BACK as u32 {
        post(WM_APP_CHAR, 8, 0);
        return true;
    }
    match to_char(kb, m & SHIFT != 0, fg) {
        Some(' ') if !capturing => false,
        Some(c) => {
            if capturing {
                post(WM_APP_CHAR, c as usize, 0);
            } else {
                // Mientras nuestra ventana toma el primer plano, las teclas siguientes también vienen aquí.
                CAPTURE_UNTIL.store(now + 1500, Relaxed);
                post(WM_APP_SHOW, c as usize, 1);
            }
            true
        }
        None => false,
    }
}

unsafe extern "system" fn proc_(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lp as *const KBDLLHOOKSTRUCT);
        if kb.vkCode != MASK_VK as u32 && handle(kb, wp as u32) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}
