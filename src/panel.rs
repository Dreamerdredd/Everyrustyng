//! Filas del panel de configuración: textos, valores y cambios. Solo tablas dentro del exe:
//! no hay ventana aparte ni nada en memoria mientras no se abre.

use crate::config::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    Preset,
    Combo(usize),
    Field(usize),
    Disk(char),
    Reset,
}

/// Título y explicación de cada ajuste, en el orden de `config` (SHOW..=START).
const LABELS: [(&str, &str); START + 1] = [
    ("Mostrar u ocultar la barra", "Desde cualquier programa"),
    ("Abrir el resultado", "Además de Intro, que siempre abre"),
    ("Abrir su carpeta", "Muestra dónde está guardado"),
    ("Abrir como administrador", "Solo programas"),
    ("Copiar la ruta", "O el resultado de la calculadora"),
    ("Abrir esta configuración", "También con el engranaje de la barra"),
    ("Posición", "O arrastra la barra desde la lupa"),
    ("Ancho", "O arrastra los lados de la barra"),
    ("Filas visibles", "O arrastra el borde de abajo"),
    ("Tamaño", "Agranda o reduce el texto y los iconos"),
    ("Tema", "Colores de la barra"),
    ("Siempre encima", "Por delante de las demás ventanas"),
    ("Cerrar al hacer clic fuera", "En «No» se cierra con Esc, la X o el atajo"),
    ("Cerrar al abrir un resultado", "En «No» la barra sigue ahí para abrir más"),
    ("Escribir con Inicio abierto", "Teclear en el menú Inicio busca con Lince"),
];

pub fn count(disks: &[char]) -> usize {
    LABELS.len() + disks.len() + 2
}

pub fn row(i: usize, disks: &[char]) -> Row {
    match i {
        0 => Row::Preset,
        _ if i <= CONFIG + 1 => Row::Combo(i - 1),
        _ if i <= LABELS.len() => Row::Field(i - 1),
        _ => disks.get(i - LABELS.len() - 1).map_or(Row::Reset, |&d| Row::Disk(d)),
    }
}

fn disk_bit(d: char) -> i32 {
    1 << (d as u32 - 'A' as u32)
}

/// Sí/No: se cambia con un clic en cualquier parte de la fila.
pub fn is_toggle(r: Row) -> bool {
    match r {
        Row::Field(i) => FIELDS[i].3 == 1,
        Row::Disk(_) => true,
        _ => false,
    }
}

/// (título, explicación, valor)
pub fn texts(r: Row, c: &Config) -> (String, &'static str, String) {
    let yes = |b: bool| if b { "Sí" } else { "No" }.to_string();
    match r {
        Row::Preset => {
            let p = c.preset().map_or(("Personalizado", "Con atajos cambiados por ti"), |i| (PRESETS[i].0, PRESETS[i].1));
            ("Preajuste de atajos".into(), p.1, p.0.into())
        }
        Row::Combo(i) => (LABELS[i].0.into(), LABELS[i].1, combo_name(c.0[i])),
        Row::Field(i) => {
            let v = c.0[i];
            let value = match i {
                POS => ["Abajo", "Centro", "Arriba", "Libre"][v as usize].into(),
                WIDTH => format!("{v} px"),
                ROWS => v.to_string(),
                SCALE => format!("{v} %"),
                LIGHT => if v == 1 { "Claro" } else { "Oscuro" }.into(),
                _ => yes(v == 1),
            };
            (LABELS[i].0.into(), LABELS[i].1, value)
        }
        Row::Disk(d) => (format!("Buscar en el disco {d}:"), "En «No» su índice no ocupa nada", yes(c.0[SKIP] & disk_bit(d) == 0)),
        Row::Reset => ("Restablecer todo".into(), "Vuelve a los ajustes iniciales", String::new()),
    }
}

/// Cambia el valor un paso hacia delante (d = 1) o hacia atrás (d = -1).
pub fn change(r: Row, c: &mut Config, d: i32) {
    match r {
        Row::Preset => {
            let n = PRESETS.len() as i32;
            let p = c.preset().map_or(if d > 0 { 0 } else { n - 1 }, |p| (p as i32 + d).rem_euclid(n));
            c.0[..=CONFIG].copy_from_slice(&PRESETS[p as usize].2);
        }
        Row::Field(i) => {
            let (_, _, min, max) = FIELDS[i];
            c.0[i] = match i {
                WIDTH => (c.0[i] + d * 20).clamp(min, max),
                SCALE => (c.0[i] + d * 10).clamp(min, max),
                ROWS => (c.0[i] + d).clamp(min, max),
                _ => (c.0[i] + d).rem_euclid(max + 1),
            };
        }
        Row::Disk(l) => c.0[SKIP] ^= disk_bit(l),
        Row::Combo(_) | Row::Reset => {}
    }
}

/// Asigna un atajo nuevo; si no puede ser, dice por qué.
pub fn set_combo(c: &mut Config, i: usize, combo: i32) -> Result<(), String> {
    if !valid(combo, i == SHOW) {
        return Err(format!("{} no se puede usar: prueba con Ctrl, Alt o F1-F12 y otra tecla", combo_name(combo)));
    }
    if let Some(o) = (SHOW..=CONFIG).find(|&o| o != i && c.0[o] == combo) {
        return Err(format!("{} ya lo usa «{}»", combo_name(combo), LABELS[o].0));
    }
    c.0[i] = combo;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filas_y_cambios() {
        let disks = ['C', 'D'];
        let rows: Vec<Row> = (0..count(&disks)).map(|i| row(i, &disks)).collect();
        assert_eq!(rows[0], Row::Preset);
        assert_eq!(rows[1], Row::Combo(SHOW));
        assert_eq!(rows[CONFIG + 1], Row::Combo(CONFIG));
        assert_eq!(rows[CONFIG + 2], Row::Field(POS));
        assert_eq!(rows[START + 1], Row::Field(START));
        assert_eq!(rows[START + 2..], [Row::Disk('C'), Row::Disk('D'), Row::Reset]);

        // Dar la vuelta completa en ambos sentidos nunca se sale de los límites.
        let mut c = Config::default();
        for &r in &rows {
            for d in [1, -1] {
                for _ in 0..80 {
                    change(r, &mut c, d);
                    texts(r, &c);
                    assert!(FIELDS.iter().zip(c.0).all(|(f, v)| f.2 <= v && v <= f.3));
                }
            }
        }
        let mut c = Config::default();
        change(Row::Preset, &mut c, 1);
        assert_eq!(texts(Row::Preset, &c).2, "Mano izquierda");
        assert!(set_combo(&mut c, OPEN, CTRL | b'D' as i32).is_err()); // ya es «Abrir su carpeta»
        assert!(set_combo(&mut c, OPEN, b'D' as i32).is_err());
        assert!(set_combo(&mut c, OPEN, CTRL | b'F' as i32).is_ok());
        assert_eq!(texts(Row::Preset, &c).2, "Personalizado");
        change(Row::Disk('D'), &mut c, 1);
        assert_eq!(c.0[SKIP], 8);
    }
}
