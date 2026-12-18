//! Lista de apps = la carpeta "Todas las aplicaciones" de Inicio (shell:AppsFolder).
//! Incluye programas normales y de la Tienda. COM a mano para no añadir dependencias.

use crate::fold::fold;
use crate::wide::from_pwstr;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Shell::{BHID_EnumItems, FOLDERID_AppsFolder, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING};

pub struct App {
    pub name: String,
    pub folded: Vec<u8>,
    pub target: String,
}

const IID_ISHELLITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
const IID_IENUMSHELLITEMS: GUID = GUID::from_u128(0x70629033_e363_4a28_a567_0db78006e6d7);

#[repr(C)]
struct Unknown {
    qi: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}
#[repr(C)]
struct ShellItemVtbl {
    base: Unknown,
    bind_to_handler: unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> HRESULT,
    get_parent: usize,
    get_display_name: unsafe extern "system" fn(*mut c_void, SIGDN, *mut *mut u16) -> HRESULT,
}
#[repr(C)]
struct EnumVtbl {
    base: Unknown,
    next: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> HRESULT,
}

unsafe fn vt<T>(obj: *mut c_void) -> &'static T {
    &**(obj as *const *const T)
}

unsafe fn display_name(item: *mut c_void, kind: SIGDN) -> String {
    let mut p: *mut u16 = null_mut();
    if (vt::<ShellItemVtbl>(item).get_display_name)(item, kind, &mut p) < 0 {
        return String::new();
    }
    let s = from_pwstr(p);
    CoTaskMemFree(p as _);
    s
}

pub fn enumerate() -> Vec<App> {
    let mut out: Vec<App> = Vec::new();
    unsafe {
        let co = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _) >= 0;
        let mut folder: *mut c_void = null_mut();
        if SHGetKnownFolderItem(&FOLDERID_AppsFolder, 0, null_mut(), &IID_ISHELLITEM, &mut folder) >= 0 {
            let mut en: *mut c_void = null_mut();
            let fv = vt::<ShellItemVtbl>(folder);
            if (fv.bind_to_handler)(folder, null_mut(), &BHID_EnumItems, &IID_IENUMSHELLITEMS, &mut en) >= 0 {
                loop {
                    let mut item: *mut c_void = null_mut();
                    let mut got = 0u32;
                    if (vt::<EnumVtbl>(en).next)(en, 1, &mut item, &mut got) != 0 || got == 0 || item.is_null() {
                        break;
                    }
                    let name = display_name(item, SIGDN_NORMALDISPLAY);
                    let parsing = display_name(item, SIGDN_PARENTRELATIVEPARSING);
                    (vt::<ShellItemVtbl>(item).base.release)(item);
                    if !name.is_empty() && !parsing.is_empty() && !out.iter().any(|a| a.name == name) {
                        out.push(App { folded: fold(&name), name, target: format!("shell:AppsFolder\\{parsing}") });
                    }
                }
                (vt::<EnumVtbl>(en).base.release)(en);
            }
            (fv.base.release)(folder);
        }
        if co {
            CoUninitialize();
        }
    }
    out.shrink_to_fit();
    out
}
