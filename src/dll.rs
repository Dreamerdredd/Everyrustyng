//! Bibliotecas pesadas cargadas a mano, solo cuando hacen falta: enlazadas de la forma normal,
//! Windows las cargaría (con su memoria) siempre. shell32 y ole32 solo las usan el ayudante y el
//! instalador; advapi32, el instalador; shcore, solo quien tiene varios monitores. dwmapi está aquí para que
//! venga siempre de la carpeta de Windows y no de la del exe (el instalador se abre desde Descargas).

use crate::wide::w;
use std::ffi::{c_void, CStr};
use std::ptr::null_mut;
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::Graphics::Gdi::HMONITOR;
use windows_sys::Win32::UI::HiDpi::MONITOR_DPI_TYPE;
use windows_sys::Win32::System::Registry::HKEY;
use windows_sys::Win32::UI::Shell::{SHELLEXECUTEINFOW, SHFILEINFOW};

unsafe fn func(dll: &str, name: &CStr) -> unsafe extern "system" fn() -> isize {
    let h = LoadLibraryExW(w(dll).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
    GetProcAddress(h, name.as_ptr() as _).unwrap_or_else(|| panic!("falta {name:?}"))
}

macro_rules! from_dll {
    ($dll:literal $(fn $name:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {$(
        #[allow(non_snake_case)]
        pub unsafe fn $name($($a: $t),*) $(-> $r)? {
            let f: unsafe extern "system" fn($($t),*) $(-> $r)? = std::mem::transmute(func($dll, {
                const N: &CStr = match CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) { Ok(n) => n, Err(_) => panic!() };
                N
            }));
            f($($a),*)
        }
    )*};
}

from_dll! { "shell32.dll"
    fn SHGetFileInfoW(path: *const u16, attrs: u32, info: *mut SHFILEINFOW, size: u32, flags: u32) -> usize;
    fn SHParseDisplayName(name: *const u16, ctx: *mut c_void, pidl: *mut *mut c_void, ask: u32, got: *mut u32) -> HRESULT;
    fn ShellExecuteW(hwnd: *mut c_void, verb: *const u16, file: *const u16, args: *const u16, dir: *const u16, show: i32) -> isize;
    fn SHGetKnownFolderItem(id: *const GUID, flags: i32, token: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT;
    fn SHGetKnownFolderPath(id: *const GUID, flags: u32, token: *mut c_void, out: *mut *mut u16) -> HRESULT;
    fn ShellExecuteExW(info: *mut SHELLEXECUTEINFOW) -> i32;
}
from_dll! { "dwmapi.dll"
    fn DwmSetWindowAttribute(hwnd: *mut c_void, attr: u32, value: *const c_void, size: u32) -> HRESULT;
    fn DwmGetColorizationColor(color: *mut u32, opaque: *mut i32) -> HRESULT;
}
from_dll! { "advapi32.dll"
    fn RegSetKeyValueW(key: HKEY, sub: *const u16, name: *const u16, kind: u32, data: *const c_void, size: u32) -> u32;
    fn RegDeleteTreeW(key: HKEY, sub: *const u16) -> u32;
}
from_dll! { "shcore.dll"
    fn GetDpiForMonitor(monitor: HMONITOR, kind: MONITOR_DPI_TYPE, x: *mut u32, y: *mut u32) -> HRESULT;
}
from_dll! { "ole32.dll"
    fn CoInitializeEx(reserved: *const c_void, mode: u32) -> HRESULT;
    fn CoTaskMemFree(p: *const c_void);
}
