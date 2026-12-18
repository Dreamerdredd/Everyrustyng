//! Lince: buscador ligero para Windows.
//! Uso: lince.exe            (normal; necesita administrador para leer los discos)
//!      lince.exe --stats F  (indexa, mide memoria y velocidad, escribe el informe en F)
#![windows_subsystem = "windows"]

mod apps;
mod calc;
mod fold;
mod hook;
mod index;
mod ntfs;
mod settings;
mod ui;
mod wide;

use std::ptr::null;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, RwLock};
use std::time::Instant;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};

pub static VOLS: RwLock<Vec<index::Volume>> = RwLock::new(Vec::new());
pub static APPS: RwLock<Vec<apps::App>> = RwLock::new(Vec::new());
pub static APPS_TIME: Mutex<Option<Instant>> = Mutex::new(None);
pub static PENDING: AtomicUsize = AtomicUsize::new(0);
pub static FAILED: AtomicUsize = AtomicUsize::new(0);
pub static UI_HWND: AtomicIsize = AtomicIsize::new(0);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--stats" {
        return stats(&args[2]);
    }
    unsafe {
        CreateMutexW(null(), 0, wide::w("Local\\LinceBuscador").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return; // ya hay uno abierto
        }
    }
    let letters = ntfs::ntfs_letters();
    PENDING.store(letters.len(), Relaxed);
    for l in letters {
        std::thread::spawn(move || ntfs::run(l));
    }
    ui::run();
}

/// Devuelve la memoria no usada a Windows (como el mod de recorte del Explorador).
pub fn trim() {
    unsafe {
        HeapCompact(GetProcessHeap(), 0);
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// (memoria privada reservada, conjunto de trabajo) en bytes.
fn mem() -> (usize, usize) {
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb);
        (c.PrivateUsage, c.WorkingSetSize)
    }
}

fn stats(out: &str) {
    let mut r = Vec::new();
    let t0 = Instant::now();
    for l in ntfs::ntfs_letters() {
        let t = Instant::now();
        let res = ntfs::open(l).and_then(|h| {
            let j = ntfs::journal(h.0)?;
            ntfs::build(l, h.0, &j)
        });
        match res {
            Ok(v) => {
                r.push(format!(
                    "{l}: {} entradas, {} huecos MFT, nombres {} KB, indice {} KB, {:?}",
                    v.live,
                    v.slots(),
                    v.name_bytes() / 1024,
                    v.memory() / 1024,
                    t.elapsed()
                ));
                VOLS.write().unwrap().push(v);
            }
            Err(e) => r.push(format!("{l}: error {e}")),
        }
    }
    r.push(format!("indexado total: {:?}", t0.elapsed()));
    *APPS.write().unwrap() = apps::enumerate();
    r.push(format!("apps: {}", APPS.read().unwrap().len()));
    let (p, ws) = mem();
    r.push(format!("tras indexar: privada {} KB, conjunto de trabajo {} KB", p / 1024, ws / 1024));
    for q in ["chrome", "a", "musica", "*.pdf", "steam", "system32\\ notepad", "2+3*4", "wifi", "vsc", "index.js"] {
        let t = Instant::now();
        let items = ui::search(q);
        let first = items.first().map(|i| format!("{} | {}", i.title, i.sub)).unwrap_or_default();
        r.push(format!("'{q}': {} resultados en {:?}; 1o: {first}", items.len(), t.elapsed()));
    }
    trim();
    let (p, ws) = mem();
    r.push(format!("tras vaciar: privada {} KB, conjunto de trabajo {} KB", p / 1024, ws / 1024));
    let _ = std::fs::write(out, r.join("\r\n"));
}
