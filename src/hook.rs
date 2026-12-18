//! Teclado global: Win+S abre Lince; escribir con el menú Inicio abierto también.
//! Corre en su propio hilo para que la interfaz nunca retrase el teclado.

use crate::ui::{WM_APP_CHAR, WM_APP_SHOW};
use crate::UI_HWND;
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static EAT_S_UP: AtomicBool = AtomicBool::new(false);
static CAPTURE_UNTIL: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static FG: Cell<(isize, bool)> = const { Cell::new((0, false)) };
}

pub fn start() {
    std::thread::spawn(|| unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), GetModuleHandleW(null()), 0);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {}
    });
}

/// Tecla sin uso (0xE8): evita que Inicio se abra al soltar Win y nos deja tomar el primer plano.
pub fn send_mask() {
    unsafe {
        let mut i: [INPUT; 2] = std::mem::zeroed();
        i[0].r#type = INPUT_KEYBOARD;
        i[0].Anonymous.ki.wVk = 0xE8;
        i[1] = i[0];
        i[1].Anonymous.ki.dwFlags = KEYEVENTF_KEYUP;
        SendInput(2, i.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

fn post(msg: u32, wp: usize, lp: isize) {
    unsafe { PostMessageW(UI_HWND.load(Relaxed) as HWND, msg, wp, lp) };
}

fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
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

unsafe fn to_char(kb: &KBDLLHOOKSTRUCT, fg: HWND) -> Option<char> {
    let mut st = [0u8; 256];
    if down(VK_SHIFT) {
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
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let vk = kb.vkCode;
    if vk == VK_LWIN as u32 || vk == VK_RWIN as u32 {
        WIN_DOWN.store(is_down, Relaxed);
        return false;
    }
    if vk == b'S' as u32 {
        if is_down && WIN_DOWN.load(Relaxed) && !down(VK_CONTROL) && !down(VK_MENU) && !down(VK_SHIFT) {
            send_mask();
            post(WM_APP_SHOW, 0, 0);
            EAT_S_UP.store(true, Relaxed);
            return true;
        }
        if !is_down && EAT_S_UP.swap(false, Relaxed) {
            return true;
        }
    }
    if !is_down || WIN_DOWN.load(Relaxed) || down(VK_CONTROL) || down(VK_MENU) {
        return false;
    }
    let fg = GetForegroundWindow();
    if fg as isize == UI_HWND.load(Relaxed) {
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
    match to_char(kb, fg) {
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
        if kb.flags & LLKHF_INJECTED == 0 && handle(kb, wp as u32) {
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}
