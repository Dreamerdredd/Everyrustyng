//! Índice compacto de un volumen NTFS.
//!
//! Se guarda solo lo imprescindible por registro de la MFT, en arreglos separados
//! (estructura de arreglos, sin relleno):
//!   parent: u32  carpeta padre (número de registro MFT); EMPTY = hueco
//!   off:    u32  posición del nombre en `names`
//!   meta:   u16  longitud del nombre (14 bits) + bit de carpeta + bit "no ASCII"
//! = 10 bytes por registro + el nombre en UTF-8. Sin tamaños, fechas ni índices
//! ordenados (lo que más memoria gasta en Everything).
//!
//! Todo vive en un archivo mapeado, no en el montón: no cuenta como memoria reservada
//! y Windows puede soltar esas páginas cuando quiera sin pasar por el archivo de paginación.

use crate::fold::{find_ascii_ci, find_exact, fold, fold_into, fold_utf8_into};
use crate::wide::w;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ptr::{null, null_mut};
use std::slice::from_raw_parts_mut;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Memory::*;

/// 0 = $MFT, que nunca es carpeta padre. Así un archivo recién creado (todo ceros) ya está vacío.
pub const EMPTY: u32 = 0;
pub const ROOT: u32 = 5;
const DIR: u16 = 0x8000;
const UNI: u16 = 0x4000;
const LEN: u16 = 0x3FFF;
/// Sitio de sobra para crecer. Es espacio en disco sin tocar: no gasta memoria.
const SPARE_SLOTS: usize = 64 * 1024;
const SPARE_NAMES: usize = 4 << 20;

/// Memoria respaldada por un archivo que Windows borra solo al cerrarse.
struct Map {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    section: HANDLE,
    file: HANDLE,
}
unsafe impl Send for Map {}
unsafe impl Sync for Map {}

impl Map {
    fn new(bytes: usize) -> Map {
        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!("indice-{}-{}.tmp", std::process::id(), N.fetch_add(1, Relaxed));
        // Junto al exe (Archivos de programa): ahí solo escribe un administrador.
        let path = std::env::current_exe().unwrap_or_default().with_file_name(name);
        unsafe {
            let file = CreateFileW(
                w(&path.to_string_lossy()).as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                CREATE_ALWAYS,
                FILE_ATTRIBUTE_TEMPORARY | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED | FILE_FLAG_DELETE_ON_CLOSE,
                null_mut(),
            );
            let section = |f| CreateFileMappingW(f, null(), PAGE_READWRITE, (bytes as u64 >> 32) as u32, bytes as u32, null());
            let mut sec = section(file);
            if sec.is_null() {
                sec = section(INVALID_HANDLE_VALUE); // sin disco: memoria normal
            }
            let view = MapViewOfFile(sec, FILE_MAP_WRITE, 0, 0, 0);
            assert!(!view.Value.is_null(), "sin memoria para el índice");
            Map { view, section: sec, file }
        }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.section);
            if self.file != INVALID_HANDLE_VALUE {
                CloseHandle(self.file);
            }
        }
    }
}

/// Borra índices que quedaron de un apagón (los que están en uso no se dejan borrar).
pub fn clean_old() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(Ok(dir)) = exe.parent().map(std::fs::read_dir) else { return };
    for e in dir.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("indice-") && n.ends_with(".tmp") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub struct Volume {
    pub letter: char,
    /// Distingue este índice de otro del mismo disco creado al quitarlo y volverlo a poner.
    pub id: u32,
    // Trozos de `_map`; privados, así que no sobreviven al volumen.
    parent: &'static mut [u32],
    off: &'static mut [u32],
    meta: &'static mut [u16],
    names: &'static mut [u8],
    nlen: usize,
    pub live: usize,
    garbage: usize,
    /// Veces que se ha rehecho entero: cada una toca toda la memoria del índice.
    pub rebuilds: u32,
    _map: Map,
}

impl Volume {
    pub fn new(letter: char, slots: usize, name_bytes: usize) -> Self {
        let map = Map::new(slots * 10 + name_bytes);
        let p = map.view.Value as *mut u8;
        // SAFETY: el mapa mide slots*10 + name_bytes, empieza alineado a página y vive lo mismo que el volumen.
        unsafe {
            Volume {
                letter,
                id: 0,
                parent: from_raw_parts_mut(p as *mut u32, slots),
                off: from_raw_parts_mut(p.add(slots * 4) as *mut u32, slots),
                meta: from_raw_parts_mut(p.add(slots * 8) as *mut u16, slots),
                names: from_raw_parts_mut(p.add(slots * 10), name_bytes),
                nlen: 0,
                live: 0,
                garbage: 0,
                rebuilds: 0,
                _map: map,
            }
        }
    }

    pub fn slots(&self) -> usize {
        self.parent.len()
    }
    pub fn name_bytes(&self) -> usize {
        self.nlen
    }
    /// Bytes con datos en el índice.
    pub fn memory(&self) -> usize {
        self.slots() * 10 + self.nlen
    }

    #[inline]
    pub fn has(&self, r: u32) -> bool {
        r == ROOT || ((r as usize) < self.parent.len() && self.parent[r as usize] != EMPTY)
    }

    /// Añade o actualiza un registro. El nombre llega en UTF-16 (tal como lo da NTFS).
    pub fn set(&mut self, r: u32, parent: u32, name16: &[u16], is_dir: bool) {
        let ri = r as usize;
        // Codificar primero en un búfer de pila (NTFS: máx. 255 unidades UTF-16 = 765 bytes).
        let mut tmp = [0u8; 1024];
        let mut len = 0usize;
        let mut uni = false;
        let mut b = [0u8; 4];
        for c in char::decode_utf16(name16.iter().copied()) {
            let c = c.unwrap_or('\u{FFFD}');
            if !c.is_ascii() {
                uni = true;
            }
            let e = c.encode_utf8(&mut b).as_bytes();
            if len + e.len() > tmp.len() {
                break;
            }
            tmp[len..len + e.len()].copy_from_slice(e);
            len += e.len();
        }
        if ri >= self.slots() || self.nlen + len > self.names.len() {
            self.rebuild(self.slots().max(ri + 1) + SPARE_SLOTS);
        }
        let new_meta = len as u16 | if is_dir { DIR } else { 0 } | if uni { UNI } else { 0 };
        if self.parent[ri] != EMPTY {
            if self.meta[ri] == new_meta && self.name(ri) == &tmp[..len] {
                self.parent[ri] = parent; // solo se movió
                return;
            }
            self.garbage += (self.meta[ri] & LEN) as usize;
        } else {
            self.live += 1;
        }
        let start = self.nlen;
        self.names[start..start + len].copy_from_slice(&tmp[..len]);
        self.nlen += len;
        self.parent[ri] = parent;
        self.off[ri] = start as u32;
        self.meta[ri] = new_meta;
    }

    pub fn remove(&mut self, r: u32) {
        let ri = r as usize;
        if ri < self.parent.len() && self.parent[ri] != EMPTY {
            self.garbage += (self.meta[ri] & LEN) as usize;
            self.parent[ri] = EMPTY;
            self.meta[ri] = 0;
            self.live -= 1;
        }
    }

    #[inline]
    pub fn name(&self, ri: usize) -> &[u8] {
        let o = self.off[ri] as usize;
        &self.names[o..o + (self.meta[ri] & LEN) as usize]
    }
    #[inline]
    pub fn is_dir(&self, ri: usize) -> bool {
        self.meta[ri] & DIR != 0
    }

    pub fn needs_compact(&self) -> bool {
        self.garbage > (1 << 20) && self.garbage * 3 > self.nlen
    }

    pub fn compact(&mut self) {
        // Sin la cola de registros vacíos: menos páginas que recorrer al buscar.
        let used = self.parent.iter().rposition(|&p| p != EMPTY).map_or(0, |p| p + 1);
        self.rebuild(used + 4096);
    }

    /// Pasa el índice a un archivo nuevo sin los restos de borrados y renombrados, y guarda
    /// una sola vez cada nombre repetido (index.js, desktop.ini, LICENSE...).
    fn rebuild(&mut self, slots: usize) {
        let mut n = Volume::new(self.letter, slots, self.nlen + SPARE_NAMES);
        n.id = self.id;
        n.live = self.live;
        n.rebuilds = self.rebuilds + 1;
        // Tabla de dispersión con solo la posición de cada nombre (4 bytes por hueco).
        let mask = (self.live * 3 / 2).next_power_of_two().max(1024) - 1;
        let mut seen = vec![u32::MAX; mask + 1];
        for ri in 0..self.slots().min(slots) {
            if self.parent[ri] == EMPTY {
                continue;
            }
            let name = self.name(ri);
            let hash = name.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
            let mut i = (hash ^ (hash >> 32)) as usize & mask;
            let at = loop {
                let o = seen[i] as usize;
                if seen[i] == u32::MAX {
                    let o = n.nlen;
                    n.names[o..o + name.len()].copy_from_slice(name);
                    n.nlen += name.len();
                    seen[i] = o as u32;
                    break o;
                }
                // Si coincide con el principio de otro nombre también vale: la longitud va aparte.
                if n.names[..n.nlen].get(o..o + name.len()) == Some(name) {
                    break o;
                }
                i = (i + 1) & mask;
            };
            n.parent[ri] = self.parent[ri];
            n.meta[ri] = self.meta[ri];
            n.off[ri] = at as u32;
        }
        *self = n;
    }

    /// Ruta completa (C:\carpeta\archivo). Devuelve false si el registro ya no existe.
    pub fn path(&self, r: u32, out: &mut String) -> bool {
        let mut chain = [0u32; 128];
        let mut d = 0;
        let mut cur = r;
        while cur != ROOT {
            let ci = cur as usize;
            if d == chain.len() || ci >= self.parent.len() || self.parent[ci] == EMPTY {
                return false;
            }
            chain[d] = cur;
            d += 1;
            cur = self.parent[ci];
        }
        out.clear();
        out.push(self.letter);
        out.push(':');
        if d == 0 {
            out.push('\\');
        }
        for i in (0..d).rev() {
            out.push('\\');
            out.push_str(std::str::from_utf8(self.name(chain[i] as usize)).unwrap_or("?"));
        }
        true
    }

    /// Registro que cuelga de `parent` con ese nombre.
    pub fn child(&self, parent: u32, name: &str) -> Option<u32> {
        let (f, mut tmp) = (fold(name), Vec::new());
        let same = |i: usize| std::str::from_utf8(self.name(i)).is_ok_and(|n| n == name || n.to_lowercase() == name.to_lowercase());
        (0..self.parent.len()).find(|&i| self.parent[i] == parent && self.name_eq_folded(i, &f, &mut tmp) && same(i)).map(|i| i as u32)
    }

    /// Registro de una ruta relativa a la raíz ("" = la raíz).
    pub fn find_path(&self, rel: &str) -> Option<u32> {
        rel.split('\\').filter(|c| !c.is_empty()).try_fold(ROOT, |p, c| self.child(p, c))
    }

    fn name_eq_folded(&self, ri: usize, folded: &[u8], tmp: &mut Vec<u8>) -> bool {
        let n = self.name(ri);
        if self.meta[ri] & UNI == 0 {
            n.len() == folded.len() && n.eq_ignore_ascii_case(folded)
        } else {
            fold_utf8_into(n, tmp);
            tmp.as_slice() == folded
        }
    }

    /// Quita del índice carpetas que nadie busca (WinSxS, temporales, cachés...)
    /// y todo lo que cuelga de ellas. Patrones relativos a la raíz, '*' = cualquier carpeta.
    pub fn exclude(&mut self, patterns: &[&str]) -> usize {
        let n = self.parent.len();
        let mut tmp = Vec::new();
        let mut ex: Vec<u32> = Vec::new();
        for pat in patterns {
            let comps: Vec<Vec<u8>> = pat.split('\\').filter(|c| !c.is_empty()).map(fold).collect();
            let mut cur = vec![ROOT];
            for comp in &comps {
                let star = comp.as_slice() == b"*";
                let mut next = Vec::new();
                for ri in 0..n {
                    let p = self.parent[ri];
                    if p == EMPTY || !self.is_dir(ri) || !cur.contains(&p) {
                        continue;
                    }
                    if star || self.name_eq_folded(ri, comp, &mut tmp) {
                        next.push(ri as u32);
                    }
                }
                cur = next;
                if cur.is_empty() {
                    break;
                }
            }
            ex.extend_from_slice(&cur);
        }
        ex.retain(|&r| r != ROOT);
        // 0 = sin decidir, 1 = se queda, 2 = fuera (excluido o huérfano)
        let mut st = vec![0u8; n];
        for &r in &ex {
            st[r as usize] = 2;
        }
        let mut chain: Vec<u32> = Vec::with_capacity(128);
        for ri in 0..n {
            if self.parent[ri] == EMPTY || st[ri] != 0 {
                continue;
            }
            chain.clear();
            let mut cur = ri as u32;
            let verdict;
            loop {
                if cur == ROOT {
                    verdict = 1;
                    break;
                }
                let ci = cur as usize;
                if ci >= n || self.parent[ci] == EMPTY {
                    verdict = 2;
                    break;
                }
                if st[ci] != 0 {
                    verdict = st[ci];
                    break;
                }
                chain.push(cur);
                if chain.len() > 200 {
                    verdict = 2;
                    break;
                }
                cur = self.parent[ci];
            }
            for &c in &chain {
                st[c as usize] = verdict;
            }
        }
        let mut dropped = 0;
        for ri in 0..n {
            if st[ri] == 2 && self.parent[ri] != EMPTY {
                self.remove(ri as u32);
                dropped += 1;
            }
        }
        dropped
    }

    /// Recorre todo el volumen y deja en `top` los mejores resultados.
    pub fn search(&self, vi: u8, q: &Query, top: &mut TopK, sc: &mut Scratch) {
        if q.name_terms.is_empty() && q.path_terms.is_empty() {
            return;
        }
        let tlen = q.name_terms.first().map(|t| t.pat.len()).unwrap_or(0);
        for ri in 0..self.parent.len() {
            if self.parent[ri] == EMPTY {
                continue;
            }
            let meta = self.meta[ri];
            let name = self.name(ri);
            let uni = meta & UNI != 0;
            let hay: &[u8] = if uni {
                fold_utf8_into(name, &mut sc.fold);
                &sc.fold
            } else {
                name
            };
            let mut pos0 = 0;
            let mut ok = true;
            for (i, t) in q.name_terms.iter().enumerate() {
                match t.find(hay, uni) {
                    Some(p) => {
                        if i == 0 {
                            pos0 = p;
                        }
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            if !q.path_terms.is_empty() {
                if !self.path(ri as u32, &mut sc.path) {
                    continue;
                }
                fold_into(&sc.path, &mut sc.pathf);
                if !q.path_terms.iter().all(|t| find_exact(&sc.pathf, &t.pat).is_some()) {
                    continue;
                }
            }
            let s = score(hay, pos0, tlen, meta & DIR != 0, q.name_terms.is_empty());
            top.push(s, vi, ri as u32);
        }
    }
}

#[derive(Default)]
pub struct Scratch {
    fold: Vec<u8>,
    path: String,
    pathf: Vec<u8>,
}

pub struct Term {
    pub pat: Vec<u8>,
    pub suffix: bool,
}

impl Term {
    /// `folded`: el texto ya está normalizado (si no, es ASCII y se compara sin mayúsculas).
    #[inline]
    pub fn find(&self, hay: &[u8], folded: bool) -> Option<usize> {
        if self.suffix {
            let m = self.pat.len();
            if hay.len() < m {
                return None;
            }
            let tail = &hay[hay.len() - m..];
            let ok = if folded { tail == self.pat.as_slice() } else { tail.eq_ignore_ascii_case(&self.pat) };
            return if ok { Some(hay.len() - m) } else { None };
        }
        if folded {
            find_exact(hay, &self.pat)
        } else {
            find_ascii_ci(hay, &self.pat)
        }
    }
}

/// Consulta: palabras separadas por espacios; todas deben aparecer (Y lógico).
/// Una palabra con '\' se busca en la ruta completa; "*.pdf" = termina en ".pdf".
pub struct Query {
    pub name_terms: Vec<Term>,
    pub path_terms: Vec<Term>,
}

impl Query {
    pub fn parse(q: &str) -> Query {
        let mut name_terms = Vec::new();
        let mut path_terms = Vec::new();
        for tok in q.split_whitespace() {
            let t = tok.replace('/', "\\");
            let is_path = t.contains('\\');
            let (suffix, body) = match t.strip_prefix('*') {
                Some(rest) => (true, rest.to_string()),
                None => (false, t.clone()),
            };
            let body: String = body.chars().filter(|&c| c != '*').collect();
            let pat = fold(&body);
            if pat.is_empty() {
                continue;
            }
            let term = Term { pat, suffix: suffix && !is_path };
            if is_path {
                path_terms.push(term);
            } else {
                name_terms.push(term);
            }
        }
        Query { name_terms, path_terms }
    }

    /// Puntuación de un texto ya normalizado (apps, configuración). None si no coincide.
    pub fn score_text(&self, folded: &[u8]) -> Option<i32> {
        if self.name_terms.is_empty() {
            return None;
        }
        let mut pos0 = 0;
        for (i, t) in self.name_terms.iter().enumerate() {
            let p = t.find(folded, true)?;
            if i == 0 {
                pos0 = p;
            }
        }
        Some(score(folded, pos0, self.name_terms[0].pat.len(), true, false))
    }
}

const NOISE: [&[u8]; 24] = [
    b"dll", b"sys", b"mui", b"cat", b"manifest", b"pdb", b"pyc", b"pyd", b"tmp", b"etl", b"log", b"dat",
    b"mum", b"pri", b"winmd", b"nls", b"cache", b"bin", b"ldb", b"blob", b"idx", b"pak", b"db-wal", b"db-shm",
];

/// Más alto = mejor. Coincidencia al inicio > tras un separador > en medio; nombres cortos primero;
/// archivos internos (dll, sys, caché...) al final.
pub fn score(name: &[u8], pos: usize, tlen: usize, is_dir: bool, no_name_terms: bool) -> i32 {
    let n = name.len();
    let mut s: i32 = 0;
    let dot = if is_dir { None } else { name.iter().rposition(|&b| b == b'.').filter(|&p| p > 0) };
    if !no_name_terms {
        let stem = dot.unwrap_or(n);
        if pos == 0 {
            s += 300;
            if tlen == stem || tlen == n {
                s += 400;
            }
        } else if matches!(name[pos - 1], b' ' | b'-' | b'_' | b'.' | b'(' | b'[' | b'+' | b'&') {
            s += 150;
        }
    }
    s -= n.min(100) as i32;
    if is_dir {
        s += 30;
    }
    if let Some(p) = dot {
        let ext = &name[p + 1..];
        if NOISE.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            s -= 400;
        } else if ext.eq_ignore_ascii_case(b"lnk") {
            s -= 150;
        }
    }
    s
}

/// Los K mejores resultados sin guardar todos los aciertos.
pub struct TopK {
    k: usize,
    h: BinaryHeap<Reverse<(i32, u8, u32)>>,
}

impl TopK {
    pub fn new(k: usize) -> Self {
        TopK { k, h: BinaryHeap::with_capacity(k + 1) }
    }
    #[inline]
    pub fn push(&mut self, s: i32, v: u8, r: u32) {
        if self.h.len() < self.k {
            self.h.push(Reverse((s, v, r)));
        } else if let Some(Reverse((m, _, _))) = self.h.peek() {
            if s > *m {
                self.h.pop();
                self.h.push(Reverse((s, v, r)));
            }
        }
    }
    /// De mejor a peor.
    pub fn into_sorted(self) -> Vec<(i32, u8, u32)> {
        self.h.into_sorted_vec().into_iter().map(|Reverse(x)| x).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn find(v: &Volume, q: &str) -> Vec<String> {
        let mut top = TopK::new(10);
        v.search(0, &Query::parse(q), &mut top, &mut Scratch::default());
        let mut p = String::new();
        top.into_sorted().into_iter().map(|(_, _, r)| { v.path(r, &mut p); p.clone() }).collect()
    }

    #[test]
    fn indice_basico() {
        let mut v = Volume::new('C', 64, 256);
        v.set(30, ROOT, &u("Users"), true);
        v.set(31, 30, &u("Música"), true);
        v.set(32, 31, &u("canción.mp3"), false);
        v.set(33, ROOT, &u("Windows"), true);
        v.set(34, 33, &u("WinSxS"), true);
        v.set(35, 34, &u("cancion.dll"), false);
        assert_eq!(find(&v, "musica"), vec!["C:\\Users\\Música"]);
        assert_eq!(find(&v, "CANCION").len(), 2);
        assert_eq!(find(&v, "*.mp3"), vec!["C:\\Users\\Música\\canción.mp3"]);
        assert_eq!(find(&v, "users\\ cancion"), vec!["C:\\Users\\Música\\canción.mp3"]);
        assert_eq!(v.exclude(&["windows\\winsxs"]), 2);
        assert_eq!(find(&v, "cancion"), vec!["C:\\Users\\Música\\canción.mp3"]);
        v.set(32, 30, &u("otra.mp3"), false); // renombrado y movido
        v.remove(31);
        v.compact();
        assert_eq!(find(&v, "mp3"), vec!["C:\\Users\\otra.mp3"]);
        assert_eq!(v.live, 3);
        // Nombres repetidos se guardan una vez.
        v.set(40, 30, &u("index.js"), false);
        v.set(41, 33, &u("index.js"), false);
        v.compact();
        assert_eq!(v.name_bytes(), "Users".len() + "otra.mp3".len() + "Windows".len() + "index.js".len());
        let mut both = find(&v, "index.js");
        both.sort();
        assert_eq!(both, vec!["C:\\Users\\index.js", "C:\\Windows\\index.js"]);
    }
}
