//! Discos que no son NTFS (memorias USB, tarjetas, exFAT, FAT32, ReFS) o NTFS sin permisos de
//! administrador: se recorren las carpetas una vez y luego Windows avisa de los cambios.

use crate::disk::{self, Handle, EXCLUDES};
use crate::index::{Volume, ROOT};
use crate::wide::w;
use crate::VOLS;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows_sys::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};

const DIR: u32 = FILE_ATTRIBUTE_DIRECTORY;

/// ¿Es una de las carpetas que no se indexan? `rel` = ruta desde la raíz.
fn excluded(rel: &str) -> bool {
    EXCLUDES.iter().any(|p| {
        let (mut a, mut b) = (p.split('\\'), rel.split('\\'));
        loop {
            match (a.next(), b.next()) {
                (None, None) => return true,
                (Some(x), Some(y)) if x == "*" || x.eq_ignore_ascii_case(y) => {}
                _ => return false,
            }
        }
    })
}

/// Añade todo lo que cuelga de `rel` (vacío = el disco entero). Los números de registro son correlativos.
fn walk(v: &mut Volume, letter: char, dir: u32, rel: &str, next: &mut u32) {
    let mut todo = vec![(dir, rel.to_string())];
    while let Some((id, rel)) = todo.pop() {
        let pat = if rel.is_empty() { format!("\\\\?\\{letter}:\\*") } else { format!("\\\\?\\{letter}:\\{rel}\\*") };
        unsafe {
            let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
            let f = FindFirstFileExW(w(&pat).as_ptr(), FindExInfoBasic, &mut d as *mut _ as _, FindExSearchNameMatch, null(), FIND_FIRST_EX_LARGE_FETCH);
            if f == INVALID_HANDLE_VALUE {
                continue; // sin permiso o recién borrada
            }
            loop {
                let len = d.cFileName.iter().position(|&c| c == 0).unwrap_or(260);
                let name = &d.cFileName[..len];
                let is_dir = d.dwFileAttributes & DIR != 0;
                if !(is_dir && (name == [46] || name == [46, 46])) {
                    // Los enlaces a otras carpetas se listan, pero no se entra: podrían dar vueltas sin fin.
                    let link = d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && matches!(d.dwReserved0, 0xA000_0003 | 0xA000_000C);
                    let s = String::from_utf16_lossy(name);
                    let sub = if rel.is_empty() { s } else { format!("{rel}\\{s}") };
                    if !(is_dir && excluded(&sub)) {
                        let me = *next;
                        *next += 1;
                        v.set(me, id, name, is_dir);
                        if is_dir && !link {
                            todo.push((me, sub));
                        }
                    }
                }
                if FindNextFileW(f, &mut d) == 0 {
                    break;
                }
            }
            FindClose(f);
        }
    }
}

pub struct Source {
    h: Handle,
    event: HANDLE,
    letter: char,
    next: u32,
    buf: Vec<u32>,
    ov: Box<OVERLAPPED>,
}

impl Drop for Source {
    fn drop(&mut self) {
        // Windows aún puede estar escribiendo en `buf`: anular la espera antes de soltarlo.
        unsafe {
            let mut n = 0;
            windows_sys::Win32::System::IO::CancelIoEx(self.h.h, &*self.ov);
            GetOverlappedResult(self.h.h, &*self.ov, &mut n, 1);
            CloseHandle(self.event);
        }
    }
}

pub fn load(id: u32, letter: char) -> Result<(Volume, Source), u32> {
    let h = Handle::open(&format!("{letter}:\\"), FILE_LIST_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, id)?;
    let event = unsafe { CreateEventW(null(), 1, 0, null()) };
    let mut s = Source { h, event, letter, next: 16, buf: vec![0; 8 * 1024], ov: Box::new(unsafe { std::mem::zeroed() }) };
    // Antes de recorrer: así no se escapa lo que cambie mientras tanto.
    s.listen()?;
    let mut v = Volume::new(letter, 64 * 1024, 4 << 20);
    walk(&mut v, letter, ROOT, "", &mut s.next);
    v.compact();
    Ok((v, s))
}

impl Source {
    fn listen(&mut self) -> Result<(), u32> {
        unsafe {
            *self.ov = std::mem::zeroed();
            self.ov.hEvent = self.event;
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
            let bytes = self.buf.len() as u32 * 4;
            if ReadDirectoryChangesW(self.h.h, self.buf.as_mut_ptr() as _, bytes, 1, what, null_mut(), &mut *self.ov, None) == 0 {
                return Err(GetLastError());
            }
        }
        Ok(())
    }

    /// Aplica los cambios hasta que se pare el disco o haya que leerlo otra vez.
    pub fn watch(&mut self, id: u32) {
        let mut told = std::time::Instant::now();
        loop {
            let mut n = 0u32;
            let ok = unsafe {
                WaitForSingleObject(self.event, INFINITE);
                GetOverlappedResult(self.h.h, &*self.ov, &mut n, 1)
            };
            if ok == 0 || n == 0 || disk::stopped(id) {
                return; // disco quitado, o tantos cambios que Windows perdió la cuenta
            }
            let bytes = unsafe { std::slice::from_raw_parts(self.buf.as_ptr() as *const u8, n as usize) }.to_vec();
            if self.listen().is_err() {
                return;
            }
            let rebuilt = {
                let mut vols = VOLS.write().unwrap();
                let Some(v) = vols.iter_mut().find(|v| v.id == id) else { return };
                let before = v.rebuilds;
                self.apply(v, &bytes);
                if v.needs_compact() {
                    v.compact();
                }
                if self.next as usize > 4 * v.live + (1 << 20) {
                    return; // demasiados números gastados en archivos ya borrados: empezar de nuevo
                }
                v.rebuilds != before
            };
            if rebuilt || told.elapsed().as_secs() > 300 {
                told = std::time::Instant::now();
                disk::notify_ui();
            }
        }
    }

    /// Registros FILE_NOTIFY_INFORMATION: siguiente (4), acción (4), bytes del nombre (4), ruta UTF-16.
    fn apply(&mut self, v: &mut Volume, b: &[u8]) {
        let rd = |o: usize| b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()));
        let mut o = 0;
        let mut old = None; // renombrar = nombre viejo + nombre nuevo
        let mut last: Option<(String, u32)> = None; // los cambios suelen venir seguidos de la misma carpeta
        loop {
            let (step, action, len) = (rd(o) as usize, rd(o + 4), rd(o + 8) as usize);
            let raw: Vec<u16> = b.get(o + 12..o + 12 + len).unwrap_or(&[]).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let rel = String::from_utf16_lossy(&raw);
            let (dir, name) = rel.rsplit_once('\\').unwrap_or(("", &rel));
            let parent = match &last {
                Some((d, p)) if d == dir => Some(*p),
                _ => v.find_path(dir),
            };
            last = parent.map(|p| (dir.to_string(), p));
            let here = parent.and_then(|p| v.child(p, name));
            match action {
                FILE_ACTION_REMOVED => {
                    if let Some(r) = here {
                        let was_dir = v.is_dir(r as usize);
                        v.remove(r);
                        if was_dir {
                            v.exclude(&[]); // lo que colgaba de ella
                            last = None;
                        }
                    }
                }
                FILE_ACTION_RENAMED_OLD_NAME => {
                    old = here;
                    last = None;
                }
                FILE_ACTION_ADDED | FILE_ACTION_RENAMED_NEW_NAME => {
                    let known = old.take().filter(|_| action == FILE_ACTION_RENAMED_NEW_NAME);
                    let is_dir = known.map_or_else(
                        || {
                            let a = unsafe { GetFileAttributesW(w(&format!("\\\\?\\{}:\\{rel}", self.letter)).as_ptr()) };
                            a != INVALID_FILE_ATTRIBUTES && a & DIR != 0
                        },
                        |r| v.is_dir(r as usize),
                    );
                    let wide: Vec<u16> = name.encode_utf16().collect();
                    match parent {
                        Some(p) if here.is_none() && !name.is_empty() && !(is_dir && excluded(&rel)) => {
                            let r = known.unwrap_or(self.next);
                            self.next = self.next.max(r + 1);
                            v.set(r, p, &wide, is_dir);
                            if is_dir && known.is_none() {
                                // Puede llegar ya llena, movida desde otro sitio.
                                // shortcut: se lee con el índice bloqueado; si mover carpetas enormes
                                // frenara la búsqueda, leerla antes en un índice aparte.
                                walk(v, self.letter, r, &rel, &mut self.next);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            if step == 0 {
                return;
            }
            o += step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluir_por_ruta() {
        assert!(excluded("windows\\winsxs"));
        assert!(excluded("Users\\Ana\\AppData\\Local\\Temp"));
        assert!(!excluded("Users\\Ana\\AppData\\Local"));
        assert!(!excluded("Users\\Ana\\AppData\\Local\\Temp\\x"));
        assert!(!excluded("otra\\Windows\\WinSxS"));
    }

    #[test]
    fn cambios() {
        let rec = |items: &[(u32, &str)]| {
            let mut b: Vec<u8> = Vec::new();
            for (i, (a, n)) in items.iter().enumerate() {
                let name: Vec<u8> = n.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
                let size = (12 + name.len()).next_multiple_of(4);
                let step = if i + 1 == items.len() { 0 } else { size as u32 };
                let at = b.len();
                for x in [step, *a, name.len() as u32] {
                    b.extend(x.to_le_bytes());
                }
                b.extend(name);
                b.resize(at + size, 0);
            }
            b
        };
        // Letra inexistente: solo cuentan los avisos, no el disco.
        let h = Handle::open("NUL", 0, 0, 0).unwrap();
        let mut s = Source { h, event: null_mut(), letter: '?', next: 16, buf: vec![], ov: Box::new(unsafe { std::mem::zeroed() }) };
        let mut v = Volume::new('E', 64, 1024);
        let u = |t: &str| t.encode_utf16().collect::<Vec<_>>();
        v.set(16, ROOT, &u("Fotos"), true);
        v.set(17, 16, &u("playa.jpg"), false);
        s.next = 18;
        s.apply(&mut v, &rec(&[(1, "Fotos\\Año.png"), (4, "Fotos\\playa.jpg"), (5, "Fotos\\mar.jpg"), (1, "nota.txt")]));
        assert!(v.find_path("fotos\\año.png").is_some());
        assert_eq!(v.find_path("Fotos\\mar.jpg"), Some(17));
        assert!(v.find_path("Fotos\\playa.jpg").is_none());
        s.apply(&mut v, &rec(&[(1, "nota.txt"), (4, "Fotos"), (5, "Viaje")]));
        assert_eq!((v.live, v.find_path("viaje\\mar.jpg")), (4, Some(17)));
        s.apply(&mut v, &rec(&[(2, "Viaje")]));
        assert_eq!(v.live, 1); // solo queda nota.txt
    }
}
