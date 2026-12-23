//! Panel de configuración: se dibuja en la misma ventana que la barra, así que cerrado no ocupa nada.
//! Una sola lista de controles (`controls`) sirve para pintar, para el ratón y para el teclado.

use crate::config::*;
use crate::draw::{Canvas, Rc};
use crate::lang::{english, t, tf};
use crate::ui::{accent, changed, note, place, px, ratio, redraw, st, Hit};
use crate::{disk, hook, VOLS};
use std::sync::atomic::Ordering::Relaxed;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

/// Tamaño del panel a 96 ppp.
pub const W: i32 = 680;
pub const H: i32 = 540;
const M: i32 = 16;
const TOP: i32 = 104;
const FOOT: i32 = 34;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ctl {
    Tabs,
    Presets,
    Combo(usize),
    Screen,
    Slider(usize),
    Choice(usize),
    Switch(usize),
    Disk(usize),
    Reset,
}

const TABS: [(&str, [&str; 2]); 4] = [
    ("\u{E765}", ["Atajos", "Shortcuts"]),
    ("\u{E790}", ["Aspecto", "Appearance"]),
    ("\u{E9E9}", ["Comportamiento", "Behavior"]),
    ("\u{EDA2}", ["Discos", "Drives"]),
];

/// (icono, título, explicación) de cada ajuste.
fn label(i: usize) -> (&'static str, &'static str, &'static str) {
    match i {
        SHOW => ("\u{E8A7}", t("Mostrar u ocultar la barra", "Show or hide the bar"), t("Desde cualquier programa", "From any program")),
        OPEN => ("\u{E768}", t("Abrir el resultado", "Open the result"), t("Además de Intro, que siempre abre", "Besides Enter, which always opens it")),
        FOLDER => ("\u{E838}", t("Abrir su carpeta", "Open its folder"), t("Muestra dónde está guardado", "Shows where it is stored")),
        ADMIN => ("\u{E7EF}", t("Abrir como administrador", "Run as administrator"), t("Solo programas", "Programs only")),
        COPY => ("\u{E8C8}", t("Copiar la ruta", "Copy the path"), t("O el resultado de la calculadora", "Or the calculator result")),
        CONFIG => ("\u{E713}", t("Abrir esta configuración", "Open these settings"), t("También con el engranaje", "The gear works too")),
        POS => ("\u{E7F4}", t("Posición", "Position"), t("O arrastra la barra en la pantalla de arriba", "Or drag the bar on the screen above")),
        WIDTH => ("", t("Ancho", "Width"), "px"),
        ROWS => ("", t("Resultados a la vista", "Visible results"), ""),
        SCALE => ("", t("Tamaño del texto", "Text size"), "%"),
        LIGHT => ("\u{E708}", t("Tema", "Theme"), t("Colores de la barra", "Colors of the bar")),
        TOPMOST => ("\u{E840}", t("Siempre encima", "Always on top"), t("La barra se ve por delante de las demás ventanas", "The bar stays in front of other windows")),
        OUTSIDE => ("\u{E8B0}", t("Cerrar al tocar fuera", "Close when clicking outside"), t("Un clic en cualquier otra parte la cierra", "A click anywhere else closes it")),
        ONOPEN => ("\u{E8A7}", t("Al abrir algo, la barra…", "When something opens, the bar…"), ""),
        START => ("\u{E765}", t("Buscar desde el menú Inicio", "Search from the Start menu"), t("Con Inicio abierto, escribe y sale Lince", "With Start open, type and Lince appears")),
        // Con los dos nombres: quien acabe en el idioma equivocado tiene que poder encontrarlo.
        _ => ("\u{F2B7}", t("Idioma · Language", "Language · Idioma"), t("El de Windows o el que elijas", "The one Windows uses, or your choice")),
    }
}

fn options(i: usize) -> &'static [&'static str] {
    match i {
        POS if english() => &["Bottom", "Center", "Top", "Free"],
        POS => &["Abajo", "Centro", "Arriba", "Libre"],
        LIGHT if english() => &["Dark", "Light"],
        LIGHT => &["Oscuro", "Claro"],
        LANG if english() => &["Automatic", "Español", "English"],
        LANG => &["Automático", "Español", "English"],
        _ if english() => &["Fades out", "Closes", "Stays"],
        _ => &["Suave", "Al momento", "Se queda"],
    }
}

/// Controles de una pestaña con su sitio, a 96 ppp.
pub fn controls(tab: usize, disks: usize) -> Vec<(Ctl, Rc)> {
    let r = W - M;
    let mut v = vec![(Ctl::Tabs, [M, 58, r, 94])];
    match tab {
        0 => {
            v.push((Ctl::Presets, [M, TOP, r, TOP + 108]));
            v.extend((SHOW..=CONFIG).map(|i| (Ctl::Combo(i), [M, 220 + i as i32 * 46, r, 262 + i as i32 * 46])));
        }
        1 => {
            v.push((Ctl::Screen, [M, TOP, 436, TOP + 236]));
            v.extend([WIDTH, ROWS, SCALE].iter().zip(0..).map(|(&i, n)| (Ctl::Slider(i), [446, TOP + n * 80, r, TOP + n * 80 + 76])));
            v.push((Ctl::Choice(POS), [M, 350, r, 408]));
            v.push((Ctl::Choice(LIGHT), [M, 414, r, 472]));
        }
        2 => {
            let list = [Ctl::Choice(ONOPEN), Ctl::Switch(OUTSIDE), Ctl::Switch(START), Ctl::Switch(TOPMOST), Ctl::Choice(LANG)];
            v.extend(list.iter().zip(0..).map(|(&c, n)| (c, [M, TOP + n * 64, r, TOP + n * 64 + 58])));
        }
        _ => {
            let step = (394 / disks.max(1) as i32).min(62); // con muchos discos, filas más bajas
            v.extend((0..disks).map(|n| (Ctl::Disk(n), [M, TOP + n as i32 * step, r, TOP + n as i32 * step + step - 4])));
        }
    }
    v.push((Ctl::Reset, [r - 130, H - 29, r, H - 5]));
    v
}

fn here() -> Vec<(Ctl, Rc)> {
    controls(st().tab, st().disks.len())
}

/// Trozos en los que se puede pulsar dentro de un control.
fn parts(c: Ctl, [l, t, r, b]: Rc) -> Vec<Rc> {
    let split = |l: i32, r: i32, n: i32, gap: i32, t: i32, b: i32| {
        let w = (r - l - gap * (n - 1)) / n;
        (0..n).map(|i| [l + i * (w + gap), t, l + i * (w + gap) + w, b]).collect()
    };
    match c {
        Ctl::Tabs => split(l, r, TABS.len() as i32, 4, t, b),
        Ctl::Presets => split(l, r, PRESETS.len() as i32, 8, t, b),
        Ctl::Choice(i) => {
            let (n, m) = (options(i).len() as i32, (t + b) / 2);
            split(r - 12 - n * 88, r - 12, n, 0, m - 16, m + 16)
        }
        _ => vec![[l, t, r, b]],
    }
}

fn inside([l, t, r, b]: Rc, x: i32, y: i32) -> bool {
    (l..r).contains(&x) && (t..b).contains(&y)
}

/// Control y trozo bajo el puntero (en píxeles de la ventana).
pub fn hit(x: i32, y: i32) -> Hit {
    for (i, (c, rc)) in here().into_iter().enumerate() {
        if let Some(p) = parts(c, rc).iter().position(|r| inside(r.map(px), x, y)) {
            return Hit::Ctl(i, p);
        }
    }
    Hit::Nothing
}

fn step(i: usize) -> i32 {
    match i {
        WIDTH => 20,
        SCALE => 10,
        _ => 1,
    }
}

fn preset(c: &mut Config, i: usize) {
    c.0[..=CONFIG].copy_from_slice(&PRESETS[i].2);
}

/// Un paso hacia delante (1) o hacia atrás (-1) con el teclado. false = nada que cambiar.
fn nudge(c: &mut Config, ctl: Ctl, d: i32) -> bool {
    let old = c.clone();
    match ctl {
        Ctl::Presets => {
            let p = c.preset().map_or(0, |p| (p as i32 + d).clamp(0, PRESETS.len() as i32 - 1));
            preset(c, p as usize);
        }
        Ctl::Slider(i) | Ctl::Choice(i) | Ctl::Switch(i) => c.0[i] = (c.0[i] + d * step(i)).clamp(FIELDS[i].2, FIELDS[i].3),
        _ => {}
    }
    *c != old
}

/// Asigna un atajo nuevo; si no puede ser, dice por qué.
fn set_combo(c: &mut Config, i: usize, combo: i32) -> Result<(), String> {
    if !valid(combo, i == SHOW) {
        return Err(tf!("{} no se puede usar: prueba con Ctrl, Alt o F1-F12 y otra tecla", "{} can’t be used: try Ctrl, Alt or F1-F12 with another key", combo_name(combo)));
    }
    if let Some(o) = (SHOW..=CONFIG).find(|&o| o != i && c.0[o] == combo) {
        return Err(tf!("{} ya lo usa «{}»", "{} is already used by “{}”", combo_name(combo), label(o).1));
    }
    c.0[i] = combo;
    Ok(())
}

unsafe fn set_tab(tab: usize) {
    let s = st();
    s.tab = tab;
    s.sel = 0;
    if tab == TABS.len() - 1 {
        disk::scan(); // por si alguno falló antes o acaba de desbloquearse
        s.disks = disk::list();
    }
    s.armed = false;
    note("");
}

fn toggle_disk(n: usize) {
    let s = st();
    s.cfg.0[SKIP] ^= 1 << (s.disks[n].letter as u32 - 'A' as u32);
}

/// Pulsar un control con el ratón o con Intro.
unsafe fn press(ctl: Ctl, part: usize) {
    let s = st();
    let armed = std::mem::replace(&mut s.armed, false);
    s.note.clear();
    match ctl {
        Ctl::Tabs => return set_tab(part),
        Ctl::Combo(_) => {
            hook::RECORDING.store(true, Relaxed);
            return note(t("Pulsa las teclas nuevas · Esc cancela", "Press the new keys · Esc cancels"));
        }
        Ctl::Reset if !armed => {
            s.armed = true;
            return note(t("Se borrarán todos tus ajustes: pulsa otra vez para confirmar", "This erases all your settings: press again to confirm"));
        }
        Ctl::Reset => s.cfg = Config::default(),
        Ctl::Presets => preset(&mut s.cfg, part),
        Ctl::Choice(i) => s.cfg.0[i] = part as i32,
        Ctl::Switch(i) => s.cfg.0[i] ^= 1,
        Ctl::Disk(n) => toggle_disk(n),
        Ctl::Slider(_) | Ctl::Screen => return,
    }
    changed();
    if ctl == Ctl::Reset {
        note(t("Todo como al principio", "Everything is back to its defaults"));
    }
}

/// Botón del ratón abajo. true = se queda agarrado (deslizador o mini pantalla).
pub unsafe fn mouse_down(i: usize, part: usize, x: i32, y: i32) -> bool {
    let s = st();
    s.sel = i;
    s.keys = false;
    let ctl = here()[i].0;
    if matches!(ctl, Ctl::Slider(_) | Ctl::Screen) {
        s.armed = false;
        mouse_drag(i, x, y);
        return true;
    }
    press(ctl, part);
    false
}

/// Mueve lo que esté agarrado. Se aplica al soltar: si no, el panel cambiaría de tamaño bajo el puntero.
pub unsafe fn mouse_drag(i: usize, x: i32, y: i32) {
    let s = st();
    let (ctl, rc) = here()[i];
    match ctl {
        Ctl::Slider(f) => {
            let (l, r) = track(rc);
            let (_, _, min, max) = FIELDS[f];
            let v = min + ratio((x - l).clamp(0, r - l), max - min, r - l);
            s.cfg.0[f] = (min + ratio(v - min, 1, step(f)) * step(f)).clamp(min, max);
        }
        Ctl::Screen => {
            let (m, a) = (s.mi.rcMonitor, s.mi.rcWork);
            let [l, t, r, _] = screen(rc);
            let real = |v: i32| ratio(v, m.right - m.left, r - l);
            // El puntero agarra la barra por el centro de su cabecera.
            let half = 28 * s.mon_dpi as i32 * s.cfg.0[SCALE] / 9600;
            let fx = ratio(m.left + real(x - l) - a.left, 10000, a.right - a.left).clamp(0, 10000);
            let fy = ratio(m.top + real(y - t) - half - a.top, 10000, a.bottom - a.top).clamp(0, 10000);
            s.cfg.0[X] = if (fx - 5000).abs() < 300 { 5000 } else { fx }; // se pega al centro
            s.cfg.0[Y] = fy;
            s.cfg.0[POS] = MANUAL;
        }
        _ => {}
    }
    redraw();
}

/// Teclas del panel (Esc y el atajo de configuración los atiende la ventana).
pub unsafe fn key(vk: u16, back: bool) -> bool {
    let s = st();
    let list = here();
    s.keys = true;
    let ctl = list[s.sel.min(list.len() - 1)].0;
    let go = |d: i32| {
        let n = list.len() as i32;
        let mut i = (s.sel as i32 + d).rem_euclid(n);
        if list[i as usize].0 == Ctl::Screen {
            i = (i + d).rem_euclid(n); // con el teclado se usa «Posición»
        }
        i as usize
    };
    match vk {
        VK_DOWN | VK_UP | VK_TAB => {
            s.sel = go(if vk == VK_UP || back { -1 } else { 1 });
            s.armed = false;
            note("");
        }
        VK_LEFT | VK_RIGHT => {
            let d = if vk == VK_LEFT { -1 } else { 1 };
            if ctl == Ctl::Tabs {
                set_tab((s.tab as i32 + d).rem_euclid(TABS.len() as i32) as usize);
            } else if let Ctl::Disk(n) = ctl {
                let off = s.cfg.0[SKIP] >> (s.disks[n].letter as u32 - 'A' as u32) & 1 == 1;
                if off == (d > 0) {
                    toggle_disk(n);
                    changed();
                }
            } else if nudge(&mut s.cfg, ctl, d) {
                changed();
            }
        }
        VK_RETURN | VK_SPACE => match ctl {
            Ctl::Tabs => s.sel = go(1),
            Ctl::Presets => {}
            Ctl::Choice(i) => press(ctl, ((s.cfg.0[i] + 1) % (FIELDS[i].3 + 1)) as usize),
            _ => press(ctl, 0),
        },
        _ => return false,
    }
    redraw();
    true
}

/// Llega un atajo mientras se graba.
pub unsafe fn recorded(combo: i32) {
    let s = st();
    let Some(&(Ctl::Combo(i), _)) = here().get(s.sel) else { return };
    if combo == VK_ESCAPE as i32 {
        hook::RECORDING.store(false, Relaxed);
        return note("");
    }
    match set_combo(&mut s.cfg, i, combo) {
        Ok(()) => {
            hook::RECORDING.store(false, Relaxed);
            note(&tf!("Guardado: {}", "Saved: {}", combo_name(combo)));
            changed();
        }
        Err(e) => note(&e), // sigue esperando otro
    }
}

/// Principio y fin de la línea de un deslizador, en píxeles.
fn track(rc: Rc) -> (i32, i32) {
    (px(rc[0] + 20), px(rc[2] - 20))
}

/// Mini pantalla con la forma del monitor, centrada en su hueco, en píxeles.
fn screen(rc: Rc) -> Rc {
    let m = st().mi.rcMonitor;
    let (mw, mh) = ((m.right - m.left).max(1), (m.bottom - m.top).max(1));
    let [l, t, r, b] = rc.map(px);
    let w = (r - l).min(ratio(b - t, mw, mh));
    let h = ratio(w, mh, mw);
    let (x, y) = (l + (r - l - w) / 2, t + (b - t - h) / 2);
    [x, y, x + w, y + h]
}

const MID: u32 = DT_VCENTER;

/// Teclas dibujadas, de derecha a izquierda. Devuelve dónde empiezan.
pub unsafe fn keycaps(c: &Canvas, combo: i32, right: i32, mid: i32, tall: i32) -> i32 {
    let (p, f) = (st().pal, st().fonts[2]);
    let mut x = right;
    for k in combo_keys(combo).iter().rev() {
        let w = (c.width(f, k) + px(14)).max(px(tall));
        let r = [x - w, mid - px(tall) / 2, x, mid + px(tall) / 2];
        c.round(r, px(4), p.key_edge);
        c.round([r[0] + 1, r[1] + 1, r[2] - 1, r[3] - px(2)], px(4) - 1, p.key);
        c.text(f, p.text, k, [r[0], r[1], r[2], r[3] - px(1)], MID | DT_CENTER);
        x -= w + px(4);
    }
    x + px(4)
}

unsafe fn switch(c: &Canvas, on: bool, right: i32, mid: i32) {
    let p = st().pal;
    let (l, t, b, d) = (right - px(40), mid - px(10), mid + px(10), px(12));
    if on {
        c.round([l, t, right, b], px(10), accent());
        c.round([right - px(4) - d, mid - d / 2, right - px(4), mid - d / 2 + d], d / 2, p.card);
    } else {
        c.frame([l, t, right, b], px(10), p.sub, p.card);
        c.round([l + px(4), mid - d / 2, l + px(4) + d, mid - d / 2 + d], d / 2, p.sub);
    }
}

/// Icono, título y explicación de una fila.
unsafe fn caption(c: &Canvas, (glyph, title, sub): (&str, &str, &str), [l, t, _, b]: Rc, end: i32) {
    let s = st();
    let mid = (t + b) / 2;
    c.text(s.fonts[3], s.pal.sub, glyph, [l + px(10), t, l + px(42), b], MID | DT_CENTER);
    let x = l + px(50);
    if sub.is_empty() || b - t < px(36) {
        c.text(s.fonts[1], s.pal.text, title, [x, t, end, b], MID | DT_END_ELLIPSIS);
    } else {
        c.text(s.fonts[1], s.pal.text, title, [x, mid - px(19), end, mid + px(2)], MID | DT_END_ELLIPSIS);
        c.text(s.fonts[2], s.pal.sub, sub, [x, mid + px(1), end, mid + px(18)], MID | DT_END_ELLIPSIS);
    }
}

pub unsafe fn paint(c: &Canvas) {
    let s = st();
    let (p, acc) = (s.pal, accent());
    let (small, title) = (s.fonts[2], s.fonts[1]);
    for (i, (ctl, rc)) in here().into_iter().enumerate() {
        let hot = |part: usize| s.hover == Hit::Ctl(i, part);
        let focus = s.keys && s.sel == i;
        let r = rc.map(px);
        let mid = (r[1] + r[3]) / 2;
        let end = r[2] - px(12);
        let card = |hot: bool, on: bool| c.frame(r, px(6), if on { acc } else { p.line }, if hot { p.sel } else { p.card });
        match ctl {
            Ctl::Tabs => {
                for (n, q) in parts(ctl, rc).iter().enumerate() {
                    let q = q.map(px);
                    let on = s.tab == n;
                    if on || hot(n) {
                        c.round(q, px(6), if on { p.sel } else { p.card });
                    }
                    let color = if on { p.text } else { p.sub };
                    let (g, name) = (TABS[n].0, TABS[n].1[english() as usize]);
                    let w = px(24) + c.width(s.fonts[2], name);
                    let x = (q[0] + q[2] - w) / 2;
                    c.text(s.fonts[4], color, g, [x, q[1], x + px(20), q[3]], MID);
                    c.text(small, color, name, [x + px(24), q[1], q[2], q[3]], MID);
                    if on {
                        let m = (q[0] + q[2]) / 2;
                        let w = if focus { px(40) } else { px(12) };
                        c.round([m - w, q[3] - px(3), m + w, q[3]], px(1), acc);
                    }
                }
            }
            Ctl::Presets => {
                let now = s.cfg.preset();
                for (n, q) in parts(ctl, rc).iter().enumerate() {
                    let [l, t, r, b] = q.map(px);
                    let (name, about, keys) = (PRESETS[n].0[english() as usize], PRESETS[n].1[english() as usize], PRESETS[n].2);
                    let on = now == Some(n);
                    let edge = if on { acc } else { p.line };
                    c.frame([l, t, r, b], px(6), edge, if hot(n) { p.sel } else { p.card });
                    if on {
                        c.text(s.fonts[4], acc, "\u{E73E}", [r - px(30), t + px(8), r - px(10), t + px(28)], MID | DT_RIGHT);
                        if focus {
                            c.round([l + px(12), b - px(4), r - px(12), b - px(2)], px(1), acc);
                        }
                    }
                    c.text(title, p.text, name, [l + px(12), t + px(8), r - px(32), t + px(28)], MID | DT_END_ELLIPSIS);
                    c.text(small, p.sub, about, [l + px(12), t + px(31), r - px(10), t + px(66)], DT_WORDBREAK);
                    // El atajo principal, alineado a la izquierda.
                    let w: i32 = combo_keys(keys[SHOW]).iter().map(|k| (c.width(small, k) + px(14)).max(px(22)) + px(4)).sum();
                    keycaps(c, keys[SHOW], l + px(12) + w - px(4), b - px(21), 22);
                }
            }
            Ctl::Combo(f) => {
                let rec = s.sel == i && hook::RECORDING.load(Relaxed);
                card(hot(0), focus || rec);
                caption(c, label(f), r, r[0] + px(380));
                if rec {
                    c.text(small, acc, t("Pulsa las teclas nuevas…", "Press the new keys…"), [r[0], r[1], end, r[3]], MID | DT_RIGHT);
                } else {
                    c.text(s.fonts[4], if hot(0) { p.text } else { p.line }, "\u{E70F}", [end - px(16), r[1], end, r[3]], MID | DT_RIGHT);
                    keycaps(c, s.cfg.0[f], end - px(28), mid, 24);
                }
            }
            Ctl::Screen => paint_screen(c, rc),
            Ctl::Slider(f) => {
                card(hot(0) || s.grab == Some(i), focus);
                let (_, name, unit) = label(f);
                let v = s.cfg.0[f];
                let line = [r[0] + px(12), r[1] + px(8), end, r[1] + px(30)];
                c.text(small, p.sub, name, line, MID);
                c.text(title, p.text, format!("{v} {unit}").trim(), line, MID | DT_RIGHT);
                let ((l, e), y) = (track(rc), r[1] + px(52));
                let x = l + ratio(v - FIELDS[f].2, e - l, FIELDS[f].3 - FIELDS[f].2);
                c.round([l, y - px(2), e, y + px(2)], px(2), p.key_edge);
                c.round([l, y - px(2), x, y + px(2)], px(2), acc);
                let (big, dot) = (px(10), if hot(0) { px(6) } else { px(5) });
                c.round([x - big, y - big, x + big, y + big], big, p.key_edge);
                c.round([x - dot, y - dot, x + dot, y + dot], dot, acc);
            }
            Ctl::Choice(f) => {
                card(false, focus);
                let q: Vec<Rc> = parts(ctl, rc).iter().map(|q| q.map(px)).collect();
                let mut text = label(f);
                if f == LIGHT && s.cfg.0[f] == 1 {
                    text.0 = "\u{E706}";
                }
                if f == ONOPEN {
                    text.2 = [
                        t("Avisa y se desvanece en un segundo", "Tells you and fades out in a second"),
                        t("Desaparece en el acto", "Disappears at once"),
                        t("Sigue ahí hasta que la cierres", "Stays until you close it"),
                    ][s.cfg.0[f] as usize];
                }
                caption(c, text, r, q[0][0] - px(8));
                c.frame([q[0][0], q[0][1], q[q.len() - 1][2], q[0][3]], px(6), p.line, p.bg);
                for (n, (q, name)) in q.iter().zip(options(f)).enumerate() {
                    let on = s.cfg.0[f] == n as i32;
                    if on || hot(n) {
                        let r = [q[0] + px(3), q[1] + px(3), q[2] - px(3), q[3] - px(3)];
                        c.round(r, px(4), if on { p.key } else { p.card });
                        if on {
                            let m = (r[0] + r[2]) / 2;
                            c.round([m - px(8), r[3] - px(2), m + px(8), r[3]], px(1), acc);
                        }
                    }
                    c.text(small, if on { p.text } else { p.sub }, name, *q, MID | DT_CENTER);
                }
            }
            Ctl::Switch(f) => {
                card(hot(0), focus);
                caption(c, label(f), r, end - px(60));
                switch(c, s.cfg.0[f] == 1, end, mid);
            }
            Ctl::Disk(n) => {
                card(hot(0), focus);
                let d = &s.disks[n];
                let on = !(s.cfg.0[SKIP] >> (d.letter as u32 - 'A' as u32) & 1 == 1);
                let count = VOLS.read().unwrap().iter().find(|v| v.letter == d.letter).map(|v| v.live);
                let state = match count {
                    _ if !on => t("No se busca aquí y su índice no ocupa nada", "Not searched; its index takes no space").into(),
                    Some(n) => tf!("{} archivos y carpetas · {}", "{} files and folders · {}", thousands(n, english()), d.fs),
                    None if disk::active(d.letter) => t("Leyendo el disco…", "Reading the drive…").into(),
                    None => t("No se pudo leer. Vuelve a esta pestaña para reintentarlo", "Couldn’t read it. Come back to this tab to try again").into(),
                };
                let name = match d.name.as_str() {
                    "" if d.removable => t("Disco extraíble", "Removable drive"),
                    "" => t("Disco local", "Local drive"),
                    n => n,
                };
                let glyph = if d.removable { "\u{E88E}" } else { "\u{EDA2}" };
                caption(c, (glyph, &format!("{name} ({}:)", d.letter), &state), r, end - px(60));
                switch(c, on, end, mid);
            }
            Ctl::Reset => {
                if hot(0) || focus || s.armed {
                    c.frame(r, px(4), if focus || s.armed { acc } else { p.line }, p.card);
                }
                c.text(small, if hot(0) || s.armed { p.text } else { p.sub }, if s.armed { t("Confirmar", "Confirm") } else { t("Restablecer todo", "Reset everything") }, r, MID | DT_CENTER);
            }
        }
    }
    let (y, r) = (px(H - FOOT), px(W));
    c.round([0, y, r, y + 1], 0, p.line);
    let hint = if s.note.is_empty() { t("Los cambios se aplican solos · Esc vuelve a buscar", "Changes apply by themselves · Esc goes back to searching") } else { &s.note };
    c.text(small, if s.note.is_empty() { p.sub } else { p.text }, hint, [px(M), y, r - px(M + 140), px(H)], MID | DT_END_ELLIPSIS);
}

/// La barra a escala dentro de la pantalla: se ve cómo queda y se puede arrastrar.
unsafe fn paint_screen(c: &Canvas, rc: Rc) {
    let s = st();
    let p = s.pal;
    let q = screen(rc);
    c.frame(q, px(8), p.key_edge, p.sel);
    let m = s.mi.rcMonitor;
    let k = |v: i32| ratio(v, q[2] - q[0], (m.right - m.left).max(1));
    let head = k(56 * s.mon_dpi as i32 * s.cfg.0[SCALE] / 9600);
    let b = place(&s.cfg, &s.mi, s.mon_dpi as i32, 99, false);
    let b = [q[0] + k(b[0] - m.left), q[1] + k(b[1] - m.top), q[0] + k(b[2] - m.left), q[1] + k(b[3] - m.top)];
    c.frame(b, px(4), if s.grab.is_some() { accent() } else { p.sub }, p.bg);
    // Lupa, texto y filas insinuados.
    let bar = |x0: i32, x1: i32, y: i32, color: u32| c.round([x0, y - px(1), x1, y + px(1)], px(1), color);
    let (w, y) = (b[2] - b[0], b[1] + head / 2);
    c.round([b[0] + px(6), y - px(2), b[0] + px(10), y + px(2)], px(2), accent());
    bar(b[0] + px(15), b[0] + w / 2, y, p.text);
    let rows = s.cfg.0[ROWS];
    let step = ((b[3] - b[1] - head) / rows.max(1)).max(1);
    for n in 0..rows {
        let y = b[1] + head + step * n + step / 2;
        if y + px(2) < b[3] {
            c.round([b[0] + px(6), y - px(2), b[0] + px(10), y + px(2)], px(1), p.key_edge);
            bar(b[0] + px(15), b[0] + w * (3 + n % 3) / 6, y, p.key_edge);
        }
    }
    if s.grab.is_none() {
        // Donde haya más sitio: encima o debajo de la barra.
        let y = if b[1] - q[1] > q[3] - b[3] { (q[1] + b[1]) / 2 } else { (b[3] + q[3]) / 2 } - px(9);
        c.text(s.fonts[2], p.sub, t("Arrastra la barra a donde la quieras", "Drag the bar wherever you want it"), [q[0], y, q[2], y + px(18)], MID | DT_CENTER);
    }
}

fn thousands(n: usize, comma: bool) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(if comma { ',' } else { '.' });
        }
        o.push(c);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controles() {
        for tab in 0..TABS.len() {
            for disks in [0, 1, 3, 12, 26] {
                let v = controls(tab, disks);
                for (n, (c, r)) in v.iter().enumerate() {
                    assert!(r[0] >= 0 && r[1] >= 56 && r[2] <= W && r[3] <= H && r[0] < r[2] && r[1] < r[3], "{c:?} {r:?}");
                    for q in parts(*c, *r) {
                        assert!(q[0] >= r[0] && q[2] <= r[2] && q[1] >= r[1] && q[3] <= r[3], "{c:?} {q:?}");
                    }
                    for (d, o) in &v[..n] {
                        assert!(r[1] >= o[3] || o[1] >= r[3] || r[0] >= o[2] || o[0] >= r[2], "{c:?} pisa a {d:?}");
                    }
                }
            }
        }
        // Cada ajuste visible aparece una sola vez.
        let all: Vec<Ctl> = (0..TABS.len()).flat_map(|t| controls(t, 0)).map(|c| c.0).collect();
        for i in SHOW..=LANG {
            let n = all.iter().filter(|c| matches!(c, Ctl::Combo(f) | Ctl::Slider(f) | Ctl::Choice(f) | Ctl::Switch(f) if *f == i)).count();
            assert_eq!(n, 1, "{}", FIELDS[i].0);
        }
        for i in [POS, LIGHT, ONOPEN, LANG] {
            assert_eq!(options(i).len() as i32, FIELDS[i].3 + 1);
        }
    }

    #[test]
    fn cambios() {
        let mut c = Config::default();
        for ctl in [Ctl::Presets, Ctl::Slider(WIDTH), Ctl::Slider(ROWS), Ctl::Slider(SCALE), Ctl::Choice(POS), Ctl::Switch(OUTSIDE)] {
            for d in [1, -1] {
                for _ in 0..80 {
                    nudge(&mut c, ctl, d);
                    assert!(FIELDS.iter().zip(c.0).all(|(f, v)| f.2 <= v && v <= f.3));
                }
                assert!(!nudge(&mut c, ctl, d)); // en el tope no hay nada que guardar
            }
        }
        let mut c = Config::default();
        preset(&mut c, 1);
        assert_eq!(c.preset(), Some(1));
        assert!(set_combo(&mut c, OPEN, CTRL | b'D' as i32).is_err()); // ya es «Abrir su carpeta»
        assert!(set_combo(&mut c, OPEN, b'D' as i32).is_err());
        assert!(set_combo(&mut c, OPEN, CTRL | b'F' as i32).is_ok());
        assert_eq!(c.preset(), None);
        assert_eq!((thousands(7, false), thousands(1234, true), thousands(1234567, false)), ("7".into(), "1,234".into(), "1.234.567".into()));
    }
}
