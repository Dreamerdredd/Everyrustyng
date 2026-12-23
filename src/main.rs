//! Lince: buscador ligero para Windows.
//! Uso: lince.exe            (normal; necesita administrador para leer los discos)
//!      lince.exe --stats F  (indexa, mide memoria y velocidad, escribe el informe en F)
//!      lince.exe --ayudante (interno: lo abre el propio Lince, ver helper.rs)
#![windows_subsystem = "windows"]

mod apps;
mod calc;
mod config;
mod fold;
mod helper;
mod hook;
mod index;
mod ntfs;
mod panel;
mod settings;
mod ui;
mod wide;

use std::ptr::null;
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::RwLock;
use std::time::Instant;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};

pub static VOLS: RwLock<Vec<index::Volume>> = RwLock::new(Vec::new());
pub static APPS: RwLock<Vec<apps::App>> = RwLock::new(Vec::new());
pub static PENDING: AtomicUsize = AtomicUsize::new(0);
pub static FAILED: AtomicUsize = AtomicUsize::new(0);
pub static UI_HWND: AtomicIsize = AtomicIsize::new(0);
/// Discos que no se indexan (un bit por letra).
static SKIP: AtomicU32 = AtomicU32::new(0);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--stats" {
        return stats(&args[2]);
    }
    if args.len() == 4 && args[1] == "--ayudante" {
        return helper::main(args[2].parse().unwrap_or(0), args[3] == "1");
    }
    unsafe {
        CreateMutexW(null(), 0, wide::w("Local\\LinceBuscador").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return; // ya hay uno abierto
        }
    }
    index::clean_old();
    let cfg = config::Config::load();
    SKIP.store(cfg.0[config::SKIP] as u32, Relaxed);
    for l in ntfs::ntfs_letters() {
        if !skipped(l) {
            index_disk(l);
        }
    }
    ui::run(cfg);
}

pub fn skipped(letter: char) -> bool {
    SKIP.load(Relaxed) >> (letter as u32 - 'A' as u32) & 1 != 0
}

fn index_disk(letter: char) {
    PENDING.fetch_add(1, Relaxed);
    std::thread::spawn(move || ntfs::run(letter));
}

/// Pone o quita discos del índice al cambiar la configuración.
pub fn set_skip(mask: u32) {
    let changed = SKIP.swap(mask, Relaxed) ^ mask;
    for l in ('A'..='Z').filter(|&l| changed >> (l as u32 - 'A' as u32) & 1 != 0) {
        if skipped(l) {
            VOLS.write().unwrap().retain(|v| v.letter != l);
        } else {
            index_disk(l);
        }
    }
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
