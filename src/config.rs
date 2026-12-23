//! Ajustes: un arreglo de enteros en memoria y un `lince.ini` junto al exe
//! (en Archivos de programa: solo un administrador puede cambiarlo).

use crate::lang::{t, tf};
use std::path::PathBuf;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_CHAR};

// Atajo = tecla virtual + modificadores.
pub const CTRL: i32 = 0x100;
pub const SHIFT: i32 = 0x200;
pub const ALT: i32 = 0x400;
pub const WIN: i32 = 0x800;

// Posiciones en `Config`. Las que se ven en pantalla van primero y en el mismo orden.
pub const SHOW: usize = 0;
pub const OPEN: usize = 1;
pub const FOLDER: usize = 2;
pub const ADMIN: usize = 3;
pub const COPY: usize = 4;
pub const CONFIG: usize = 5;
pub const POS: usize = 6;
pub const WIDTH: usize = 7;
pub const ROWS: usize = 8;
pub const SCALE: usize = 9;
pub const LIGHT: usize = 10;
pub const TOPMOST: usize = 11;
pub const OUTSIDE: usize = 12;
pub const ONOPEN: usize = 13;
pub const START: usize = 14;
/// 0 = el idioma de Windows, 1 = español, 2 = inglés.
pub const LANG: usize = 15;
/// Con POS = MANUAL: centro horizontal y borde superior, en diezmilésimas de la pantalla.
pub const X: usize = 16;
pub const Y: usize = 17;
/// Discos que no se indexan: un bit por letra.
pub const SKIP: usize = 18;

pub const MANUAL: i32 = 3;
// Valores de ONOPEN.
pub const SOFT: i32 = 0;
pub const STAY: i32 = 2;

/// (clave en lince.ini, valor inicial, mínimo, máximo)
pub const FIELDS: [(&str, i32, i32, i32); 19] = [
    ("atajo_mostrar", WIN | b'S' as i32, 0, 0xFFF),
    ("atajo_abrir", CTRL | 0x20, 0, 0xFFF), // además de Intro
    ("atajo_carpeta", CTRL | 0x0D, 0, 0xFFF),
    ("atajo_administrador", CTRL | SHIFT | 0x0D, 0, 0xFFF),
    ("atajo_copiar", CTRL | b'C' as i32, 0, 0xFFF),
    ("atajo_configuracion", CTRL | 0xBC, 0, 0xFFF), // Ctrl+,
    ("posicion", 0, 0, MANUAL),
    ("ancho", 680, 440, 1400),
    ("filas", 8, 3, 16),
    ("escala", 100, 80, 160),
    ("tema_claro", 0, 0, 1),
    ("siempre_encima", 1, 0, 1),
    ("cerrar_al_tocar_fuera", 1, 0, 1),
    ("al_abrir", SOFT, 0, 2), // suave, al momento o se queda
    ("escribir_con_inicio_abierto", 1, 0, 1),
    ("idioma", 0, 0, 2),
    ("x", 5000, 0, 10000),
    ("y", 5000, 0, 10000),
    ("discos_sin_indexar", 0, 0, (1 << 26) - 1),
];

/// Preajustes: (nombre, explicación, atajos SHOW..=CONFIG); los textos, en español y en inglés.
pub const PRESETS: [([&str; 2], [&str; 2], [i32; CONFIG + 1]); 3] = [
    (
        ["Clásico", "Classic"],
        ["Win+S para buscar y combinaciones con Intro", "Win+S to search and combinations with Enter"],
        [WIN | b'S' as i32, CTRL | 0x20, CTRL | 0x0D, CTRL | SHIFT | 0x0D, CTRL | b'C' as i32, CTRL | 0xBC],
    ),
    (
        ["Mano izquierda", "Left hand"],
        ["Todo con la izquierda; la derecha sigue en el ratón", "All with your left hand; the right stays on the mouse"],
        [ALT | 0x20, CTRL | 0x20, CTRL | b'D' as i32, CTRL | b'E' as i32, CTRL | b'C' as i32, CTRL | b'G' as i32],
    ),
    (
        ["Fila central", "Home row"],
        ["J abre, K carpeta, L administrador: sin mover las manos", "J opens, K folder, L administrator: hands stay put"],
        [ALT | 0x20, CTRL | b'J' as i32, CTRL | b'K' as i32, CTRL | b'L' as i32, CTRL | b'C' as i32, CTRL | 0xBC],
    ),
];

#[derive(Clone, PartialEq, Debug)]
pub struct Config(pub [i32; FIELDS.len()]);

fn file() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("lince.ini")
}

impl Config {
    pub fn default() -> Config {
        Config(FIELDS.map(|f| f.1))
    }

    pub fn load() -> Config {
        Config::parse(&std::fs::read_to_string(file()).unwrap_or_default())
    }

    /// Lo que falte, sobre o esté mal escrito se queda en su valor inicial.
    pub fn parse(text: &str) -> Config {
        let mut c = Config::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (Some(i), Ok(v)) = (FIELDS.iter().position(|f| f.0 == k.trim()), v.trim().parse::<i32>()) else { continue };
            if i > CONFIG || valid(v, i == SHOW) {
                c.0[i] = v.clamp(FIELDS[i].2, FIELDS[i].3);
            }
        }
        c
    }

    /// Preajuste en uso, si los atajos coinciden con alguno.
    pub fn preset(&self) -> Option<usize> {
        PRESETS.iter().position(|p| self.0[..=CONFIG] == p.2)
    }

    pub fn text(&self) -> String {
        FIELDS.iter().zip(self.0).map(|(f, v)| format!("{}={v}\r\n", f.0)).collect()
    }

    pub fn save(&self) -> bool {
        std::fs::write(file(), self.text()).is_ok()
    }
}

/// Un atajo necesita Ctrl, Alt o Win (o ser F1-F24): si no, estorbaría al escribir.
/// Win solo sirve para mostrar la barra; dentro de ella Windows se queda esas combinaciones.
pub fn valid(c: i32, global: bool) -> bool {
    let vk = c & 0xFF;
    let mods = c & !0xFF;
    let f_key = (0x70..=0x87).contains(&vk);
    let letter = (0x30..=0x5A).contains(&vk);
    if vk == 0 || c != c & 0xFFF || !(f_key || mods & (CTRL | ALT | WIN) != 0) {
        return false;
    }
    if global {
        // Ctrl+letra dejaría sin copiar, pegar o guardar a todos los programas;
        // Alt+Tab, Alt+Esc, Alt+F4 y Win+L son de Windows.
        !(mods == CTRL && letter) && !matches!(c, 0x409 | 0x41B | 0x473 | 0x84C)
    } else {
        // Ctrl+A, V, X y Z hacen falta para editar lo que se escribe.
        mods & WIN == 0 && !matches!(c, 0x141 | 0x156 | 0x158 | 0x15A)
    }
}

/// Nombre del atajo: "Ctrl+Mayús+Intro".
pub fn combo_name(c: i32) -> String {
    combo_keys(c).join("+")
}

/// Teclas del atajo, una a una.
pub fn combo_keys(c: i32) -> Vec<String> {
    let mods = [(WIN, "Win"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, t("Mayús", "Shift"))];
    let mut v: Vec<String> = mods.iter().filter(|m| c & m.0 != 0).map(|m| m.1.into()).collect();
    v.push(key_name(c & 0xFF));
    v
}

fn key_name(vk: i32) -> String {
    let named = match vk {
        0x08 => t("Retroceso", "Backspace"),
        0x09 => "Tab",
        0x0D => t("Intro", "Enter"),
        0x13 => t("Pausa", "Pause"),
        0x1B => "Esc",
        0x20 => t("Espacio", "Space"),
        0x21 => t("RePág", "PgUp"),
        0x22 => t("AvPág", "PgDn"),
        0x23 => t("Fin", "End"),
        0x24 => t("Inicio", "Home"),
        0x25 => "←",
        0x26 => "↑",
        0x27 => "→",
        0x28 => "↓",
        0x2C => t("ImprPant", "PrtScn"),
        0x2D => "Insert",
        0x2E => t("Supr", "Del"),
        0x60..=0x69 => return format!("Num {}", vk - 0x60),
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        _ => "",
    };
    if !named.is_empty() {
        return named.into();
    }
    // Letras, números y signos: lo que escribe esa tecla en el teclado actual.
    match char::from_u32(unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) } & 0xFFFF) {
        Some(ch) if ch > ' ' => ch.into(),
        _ => tf!("tecla {vk}", "key {vk}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_y_atajos() {
        let d = Config::default();
        assert_eq!(Config::parse(&d.text()), d);
        let c = Config::parse("ancho=99999\r\nfilas = 5\nbasura\nescala=abc\natajo_mostrar=65\natajo_copiar=2115\nposicion=2");
        assert_eq!((c.0[WIDTH], c.0[ROWS], c.0[SCALE], c.0[POS]), (1400, 5, 100, 2));
        assert_eq!(c.0[SHOW], d.0[SHOW]); // "A" sola no vale
        assert_eq!(c.0[COPY], d.0[COPY]); // Win+C no vale dentro de la barra
        assert!(FIELDS.iter().all(|f| f.2 <= f.1 && f.1 <= f.3));
        assert!((SHOW..=CONFIG).all(|i| valid(d.0[i], i == SHOW)));
        assert!(valid(0x70, false) && valid(ALT | 0x20, true));
        assert!(!valid(CTRL | b'C' as i32, true) && !valid(CTRL | b'V' as i32, false) && !valid(ALT | 0x73, true));
        assert_eq!(d.preset(), Some(0));
        for p in &PRESETS {
            assert!((SHOW..=CONFIG).all(|i| valid(p.2[i], i == SHOW)), "{}", p.0[0]);
            assert!((0..p.2.len()).all(|i| !p.2[..i].contains(&p.2[i])), "{}: atajo repetido", p.0[0]);
        }
        assert!(!valid(SHIFT | 0x41, true) && !valid(WIN | 0x4C, true) && !valid(CTRL, true));
        assert_eq!(combo_name(d.0[SHOW]), "Win+S");
        assert_eq!(combo_name(d.0[ADMIN]), "Ctrl+Mayús+Intro");
        assert_eq!(combo_name(ALT | 0x7B), "Alt+F12");
    }
}
