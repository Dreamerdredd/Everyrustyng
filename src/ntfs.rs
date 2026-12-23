//! Lectura de la MFT (FSCTL_ENUM_USN_DATA) y seguimiento del diario USN.
//! Mismo principio que Everything, escrito desde la documentación pública de Microsoft.

use crate::index::Volume;
use crate::wide::w;
use crate::{UI_HWND, VOLS};
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::DeviceIoControl;

const FSCTL_GET_NTFS_VOLUME_DATA: u32 = 0x0009_0064;
const FSCTL_ENUM_USN_DATA: u32 = 0x0009_00B3;
const FSCTL_READ_USN_JOURNAL: u32 = 0x0009_00BB;
const FSCTL_QUERY_USN_JOURNAL: u32 = 0x0009_00F4;
const FSCTL_CREATE_USN_JOURNAL: u32 = 0x0009_00E7;
const R_CREATE: u32 = 0x100;
const R_DELETE: u32 = 0x200;
const R_OLD: u32 = 0x1000;
const R_NEW: u32 = 0x2000;
const ERR_EOF: u32 = 38;
const ERR_NOT_ACTIVE: u32 = 1179;
const FRN: u64 = 0x0000_FFFF_FFFF_FFFF;

/// Carpetas que no se indexan (ahorra memoria; nadie busca ahí).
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

#[repr(C)]
struct MftEnum {
    start: u64,
    low: i64,
    high: i64,
}
#[repr(C)]
struct ReadUsn {
    start: i64,
    mask: u32,
    only_close: u32,
    timeout: u64,
    wait_bytes: u64,
    id: u64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Journal {
    id: u64,
    first: i64,
    next: i64,
    lowest: i64,
    max: i64,
    max_size: u64,
    delta: u64,
}
#[repr(C)]
struct CreateJournal {
    max_size: u64,
    delta: u64,
}

pub struct Handle(pub HANDLE);
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn ioctl(h: HANDLE, code: u32, inp: *const c_void, inl: usize, out: *mut c_void, outl: usize) -> Result<usize, u32> {
    let mut ret = 0u32;
    let ok = unsafe { DeviceIoControl(h, code, inp, inl as u32, out, outl as u32, &mut ret, null_mut()) };
    if ok != 0 {
        Ok(ret as usize)
    } else {
        Err(unsafe { GetLastError() })
    }
}

/// Letras de los discos fijos NTFS.
pub fn ntfs_letters() -> Vec<char> {
    let mask = unsafe { GetLogicalDrives() };
    let mut v = Vec::new();
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let l = (b'A' + i) as char;
        let root = w(&format!("{l}:\\"));
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            continue; // 3 = DRIVE_FIXED
        }
        let mut fs = [0u16; 16];
        let ok = unsafe {
            GetVolumeInformationW(root.as_ptr(), null_mut(), 0, null_mut(), null_mut(), null_mut(), fs.as_mut_ptr(), 16)
        };
        if ok != 0 && fs.starts_with(&[b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0]) {
            v.push(l);
        }
    }
    v
}

pub fn open(letter: char) -> Result<Handle, u32> {
    let p = w(&format!("\\\\.\\{letter}:"));
    let h = unsafe {
        CreateFileW(p.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut())
    };
    if h == INVALID_HANDLE_VALUE {
        Err(unsafe { GetLastError() })
    } else {
        Ok(Handle(h))
    }
}

pub fn journal(h: HANDLE) -> Result<Journal, u32> {
    let mut j = Journal::default();
    let jp = &mut j as *mut Journal as *mut c_void;
    match ioctl(h, FSCTL_QUERY_USN_JOURNAL, null(), 0, jp, size_of::<Journal>()) {
        Ok(_) => Ok(j),
        Err(ERR_NOT_ACTIVE) => {
            // Igual que Everything: si el volumen no tiene diario, se crea (32 MB máx.).
            let c = CreateJournal { max_size: 32 << 20, delta: 4 << 20 };
            ioctl(h, FSCTL_CREATE_USN_JOURNAL, &c as *const _ as _, size_of::<CreateJournal>(), null_mut(), 0)?;
            ioctl(h, FSCTL_QUERY_USN_JOURNAL, null(), 0, jp, size_of::<Journal>())?;
            Ok(j)
        }
        Err(e) => Err(e),
    }
}

fn record_count(h: HANDLE) -> usize {
    let mut b = [0u64; 16];
    match ioctl(h, FSCTL_GET_NTFS_VOLUME_DATA, null(), 0, b.as_mut_ptr() as _, 128) {
        Ok(_) => {
            let frs = (b[6] & 0xFFFF_FFFF) as usize; // BytesPerFileRecordSegment (byte 48)
            let valid = b[7] as usize; // MftValidDataLength (byte 56)
            if frs > 0 { valid / frs } else { 0 }
        }
        Err(_) => 0,
    }
}

/// Recorre registros USN_RECORD_V2: (registro, padre, atributos, motivo, nombre UTF-16).
fn each_record(data: &[u8], mut f: impl FnMut(u32, u32, u32, u32, &[u16])) {
    let rd32 = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    let rd64 = |o: usize| u64::from_le_bytes(data[o..o + 8].try_into().unwrap());
    let mut o = 0;
    while o + 60 <= data.len() {
        let len = rd32(o) as usize;
        if len < 60 || o + len > data.len() {
            break;
        }
        if u16::from_le_bytes([data[o + 4], data[o + 5]]) == 2 {
            let frn = rd64(o + 8) & FRN;
            let pfrn = rd64(o + 16) & FRN;
            let nlen = u16::from_le_bytes([data[o + 56], data[o + 57]]) as usize;
            let noff = u16::from_le_bytes([data[o + 58], data[o + 59]]) as usize;
            if frn <= u32::MAX as u64 && pfrn <= u32::MAX as u64 && noff + nlen <= len {
                // El búfer está alineado a 8 y el nombre empieza en par: lectura u16 válida.
                let name = unsafe { std::slice::from_raw_parts(data.as_ptr().add(o + noff) as *const u16, nlen / 2) };
                f(frn as u32, pfrn as u32, rd32(o + 52), rd32(o + 40), name);
            }
        }
        o += len;
    }
}

/// Lee toda la MFT del volumen y devuelve el índice ya limpio y compactado.
pub fn build(letter: char, h: HANDLE, j: &Journal) -> Result<Volume, u32> {
    let slots = record_count(h).max(1024);
    let mut v = Volume::new(letter, slots + slots / 32 + 1024, slots * 22);
    let mut med = MftEnum { start: 0, low: 0, high: j.next };
    let mut buf = vec![0u64; 32 * 1024]; // 256 KB, se libera al terminar
    loop {
        let n = match ioctl(h, FSCTL_ENUM_USN_DATA, &med as *const _ as _, size_of::<MftEnum>(), buf.as_mut_ptr() as _, buf.len() * 8) {
            Ok(n) => n,
            Err(ERR_EOF) => break,
            Err(e) => return Err(e),
        };
        if n <= 8 {
            break;
        }
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, n) };
        med.start = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        each_record(&bytes[8..], |rec, parent, attrs, _, name| {
            if rec >= 24 {
                // Registros < 24: metadatos de NTFS ($MFT, $LogFile...).
                v.set(rec, parent, name, attrs & 0x10 != 0);
            }
        });
    }
    drop(buf);
    v.exclude(EXCLUDES);
    v.compact();
    Ok(v)
}

/// Hilo por volumen: indexa y luego aplica los cambios del diario USN hasta que se quite el disco.
pub fn run(letter: char) {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut first = true;
    let mut wait = 5;
    loop {
        let built = open(letter).and_then(|h| {
            let j = journal(h.0)?;
            let v = build(letter, h.0, &j)?;
            Ok((h, j, v))
        });
        if first {
            crate::PENDING.fetch_sub(1, Ordering::Relaxed);
        }
        match built {
            Ok((h, j, mut v)) => {
                v.id = id;
                {
                    let mut vols = VOLS.write().unwrap();
                    match vols.iter().position(|o| o.id == id) {
                        Some(p) => vols[p] = v,
                        // Lo quitaron en Configuración mientras se indexaba (o lo volvieron a poner y ya está).
                        None if !first || crate::skipped(letter) || vols.iter().any(|o| o.letter == letter) => return,
                        None => vols.push(v),
                    }
                }
                first = false;
                notify_ui();
                if !watch(h.0, &j, id) {
                    return;
                }
            }
            Err(_) if first => {
                crate::FAILED.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Err(_) => {}
        }
        // Diario borrado o disco formateado: reindexar, cada vez con más calma si sigue fallando.
        std::thread::sleep(std::time::Duration::from_secs(wait));
        wait = (wait * 2).min(300);
    }
}

/// Aplica los cambios del diario. false = el disco ya no está en el índice; true = hay que reindexar.
fn watch(h: HANDLE, j: &Journal, id: u32) -> bool {
    let mut buf = vec![0u64; 8 * 1024]; // 64 KB
    let mut start = j.next;
    let mut told = std::time::Instant::now();
    loop {
        let rd = ReadUsn { start, mask: R_CREATE | R_DELETE | R_OLD | R_NEW, only_close: 1, timeout: 0, wait_bytes: 1, id: j.id };
        // Bloquea hasta que haya cambios.
        let n = match ioctl(h, FSCTL_READ_USN_JOURNAL, &rd as *const _ as _, size_of::<ReadUsn>(), buf.as_mut_ptr() as _, buf.len() * 8) {
            Ok(n) if n >= 8 => n,
            _ => return true,
        };
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, n) };
        start = i64::from_le_bytes(bytes[0..8].try_into().unwrap());
        let mut vols = VOLS.write().unwrap();
        let Some(v) = vols.iter_mut().find(|v| v.id == id) else { return false };
        let slots = v.slots();
        each_record(&bytes[8..], |rec, parent, attrs, reason, name| {
            if rec < 24 {
                return;
            }
            if reason & R_DELETE != 0 {
                v.remove(rec);
            } else if v.has(parent) {
                v.set(rec, parent, name, attrs & 0x10 != 0);
            } else {
                v.remove(rec); // movido a una carpeta excluida
            }
        });
        let compact = v.needs_compact();
        if compact {
            v.compact();
        }
        // Se rehízo entero, o lleva rato apuntando cambios: avisar para devolver la memoria tocada.
        let rebuilt = compact || v.slots() != slots;
        drop(vols);
        if rebuilt || told.elapsed().as_secs() > 300 {
            told = std::time::Instant::now();
            notify_ui();
        }
    }
}

pub fn notify_ui() {
    let h = UI_HWND.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as HWND, crate::ui::WM_APP_INDEX, 0, 0);
        }
    }
}
