//! Normalización para buscar sin distinguir mayúsculas ni tildes ("musica" encuentra "Música").

#[inline]
pub fn fold_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let l = c.to_lowercase().next().unwrap_or(c);
    match l {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        _ => l,
    }
}

pub fn fold_into(s: &str, out: &mut Vec<u8>) {
    out.clear();
    let mut b = [0u8; 4];
    for c in s.chars() {
        out.extend_from_slice(fold_char(c).encode_utf8(&mut b).as_bytes());
    }
}

pub fn fold(s: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(s.len());
    fold_into(s, &mut v);
    v
}

/// Normaliza bytes UTF-8 (nombres del índice) en `out`.
pub fn fold_utf8_into(bytes: &[u8], out: &mut Vec<u8>) {
    match std::str::from_utf8(bytes) {
        Ok(s) => fold_into(s, out),
        Err(_) => {
            out.clear();
            out.extend(bytes.iter().map(|b| b.to_ascii_lowercase()));
        }
    }
}

/// Busca `needle` (ya en minúsculas) dentro de `hay` ASCII, sin distinguir mayúsculas.
#[inline]
pub fn find_ascii_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let (n, m) = (hay.len(), needle.len());
    if m == 0 {
        return Some(0);
    }
    if m > n {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    while i + m <= n {
        if hay[i].to_ascii_lowercase() == first
            && hay[i + 1..i + m]
                .iter()
                .zip(&needle[1..])
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[inline]
pub fn find_exact(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let (n, m) = (hay.len(), needle.len());
    if m == 0 {
        return Some(0);
    }
    if m > n {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    while i + m <= n {
        if hay[i] == first && &hay[i + 1..i + m] == &needle[1..] {
            return Some(i);
        }
        i += 1;
    }
    None
}
