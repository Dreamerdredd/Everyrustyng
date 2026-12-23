//! Lince: buscador ligero para Windows.
//! Uso: lince.exe            (normal; necesita administrador para leer los discos)
//!      lince.exe --stats F  (indexa, mide memoria y velocidad, escribe el informe en F)
//!      lince.exe --instalar (o llamarse LinceSetup.exe) y --desinstalar: ver setup.rs
//!      lince.exe --ayudante y --hacer (internos: los abre el propio Lince)
#![windows_subsystem = "windows"]

mod apps;
mod calc;
mod config;
mod disk;
mod dll;
mod draw;
mod fold;
mod helper;
mod hook;
#[cfg(target_env = "gnu")]
mod icon;
mod index;
mod lang;
mod ntfs;
mod panel;
mod settings;
mod setup;
mod ui;
mod walk;
mod wide;

use lang::tf;
use std::ptr::null;
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::RwLock;
use std::time::Instant;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
use windows_sys::Win32::System::SystemServices::HEAP_OPTIMIZE_RESOURCES_INFORMATION;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, ProcessMemoryPriority, SetProcessInformation, SetProcessWorkingSetSize, MEMORY_PRIORITY_INFORMATION,
    MEMORY_PRIORITY_VERY_LOW,
};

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
    if args.len() > 2 && args[1] == "--hacer" {
        std::process::exit(setup::work(&args[2..]) as i32);
    }
    let named_setup = std::env::current_exe().is_ok_and(|p| p.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")));
    match args.get(1).map(String::as_str) {
        Some("--desinstalar") => return setup::window(true),
        Some("--instalar") => return setup::window(false),
        None if named_setup => return setup::window(false),
        _ => {}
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
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS); // un lector de tarjetas vacío no debe sacar avisos
        // Si a Windows le falta memoria, que use primero la de Lince.
        let low = MEMORY_PRIORITY_INFORMATION { MemoryPriority: MEMORY_PRIORITY_VERY_LOW };
        SetProcessInformation(GetCurrentProcess(), ProcessMemoryPriority, &low as *const _ as _, std::mem::size_of_val(&low) as u32);
    }
    index::clean_old();
    let cfg = config::Config::load();
    SKIP.store(cfg.0[config::SKIP] as u32, Relaxed);
    ui::run(cfg);
}

pub fn skipped(letter: char) -> bool {
    SKIP.load(Relaxed) >> (letter as u32 - 'A' as u32) & 1 != 0
}

/// Pone o quita discos del índice al cambiar la configuración.
pub fn set_skip(mask: u32) {
    let changed = SKIP.swap(mask, Relaxed) ^ mask;
    for l in ('A'..='Z').filter(|&l| changed >> (l as u32 - 'A' as u32) & 1 != 0) {
        if skipped(l) {
            disk::stop(l);
        }
    }
    if changed != 0 {
        disk::scan();
    }
}

/// Devuelve la memoria no usada a Windows (como el mod de recorte del Explorador).
pub fn trim() {
    unsafe {
        // Que cada montón devuelva a Windows lo que guarda «por si acaso».
        let all = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: 1, Flags: 0 };
        HeapSetInformation(std::ptr::null_mut(), HeapOptimizeResources, &all as *const _ as _, std::mem::size_of_val(&all));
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
    lang::set(config::Config::load().0[config::LANG]);
    let mut r = Vec::new();
    let t0 = Instant::now();
    for d in disk::list() {
        let (l, t) = (d.letter, Instant::now());
        match disk::load(0, l) {
            Ok((v, src)) => {
                r.push(tf!(
                    "{l}: {} {} entradas, {} huecos MFT, nombres {} KB, índice {} KB, {:?}",
                    "{l}: {} {} entries, {} MFT slots, names {} KB, index {} KB, {:?}",
                    if matches!(src, disk::Source::Ntfs(_)) { lang::t("tabla NTFS,", "NTFS table,") } else { lang::t("carpetas,", "folders,") },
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
    r.push(tf!("indexado total: {:?}", "total indexing: {:?}", t0.elapsed()));
    *APPS.write().unwrap() = apps::enumerate();
    r.push(format!("apps: {}", APPS.read().unwrap().len()));
    let (p, ws) = mem();
    r.push(tf!("tras indexar: privada {} KB, conjunto de trabajo {} KB", "after indexing: private {} KB, working set {} KB", p / 1024, ws / 1024));
    for q in ["chrome", "a", "musica", "*.pdf", "steam", "system32\\ notepad", "2+3*4", "wifi", "vsc", "index.js"] {
        let t = Instant::now();
        let items = ui::search(q);
        let first = items.first().map(|i| format!("{} | {}", i.title, i.sub)).unwrap_or_default();
        r.push(tf!("'{q}': {} resultados en {:?}; 1.º: {first}", "'{q}': {} results in {:?}; 1st: {first}", items.len(), t.elapsed()));
    }
    trim();
    let (p, ws) = mem();
    r.push(tf!("tras vaciar: privada {} KB, conjunto de trabajo {} KB", "after trimming: private {} KB, working set {} KB", p / 1024, ws / 1024));
    let _ = std::fs::write(out, r.join("\r\n"));
}
