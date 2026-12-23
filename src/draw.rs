//! Lienzo para pintar una ventana de una vez: texto de GDI y rectángulos redondeados de borde suave.
//! Solo existe mientras se pinta.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

/// Izquierda, arriba, derecha, abajo.
pub type Rc = [i32; 4];

pub struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Canvas {
    pub unsafe fn new(hdc: HDC, w: i32, h: i32, bg: u32) -> Canvas {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // de arriba abajo
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let dc = CreateCompatibleDC(hdc);
        let bmp = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = SelectObject(dc, bmp);
        SetBkMode(dc, TRANSPARENT as _);
        let c = Canvas { dc, bmp, old, bits: bits as _, w, h };
        c.round([0, 0, w, h], 0, bg);
        c
    }

    pub unsafe fn finish(self, hdc: HDC) {
        BitBlt(hdc, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY);
        SelectObject(self.dc, self.old);
        DeleteObject(self.bmp);
        DeleteDC(self.dc);
    }

    /// Relleno con esquinas de radio `rad`; el borde curvo se mezcla con lo que haya debajo.
    pub unsafe fn round(&self, [l, t, r, b]: Rc, rad: i32, color: u32) {
        if self.bits.is_null() {
            return;
        }
        GdiFlush();
        let rad = rad.min((r - l) / 2).min((b - t) / 2).max(0);
        let rgb = (color & 255) << 16 | color & 0xFF00 | color >> 16 & 255; // COLORREF va al revés que el mapa de bits
        for y in t.max(0)..b.min(self.h) {
            let row = std::slice::from_raw_parts_mut(self.bits.add((y * self.w) as usize), self.w as usize);
            // Cuánto se mete esta fila en la zona de las esquinas (0 = fila recta).
            let dy = (t + rad - y).max(y - (b - 1 - rad));
            if dy <= 0 {
                row[l.clamp(0, self.w) as usize..r.clamp(0, self.w) as usize].fill(rgb);
                continue;
            }
            for x in l.max(0)..r.min(self.w) {
                let dx = (l + rad - x).max(x - (r - 1 - rad));
                let p = &mut row[x as usize];
                if dx <= 0 {
                    *p = rgb;
                    continue;
                }
                let d = ((dx as f32 - 0.5).powi(2) + (dy as f32 - 0.5).powi(2)).sqrt();
                *p = mix(*p, rgb, ((rad as f32 + 0.5 - d) * 256.0).clamp(0.0, 256.0) as u32);
            }
        }
    }

    /// Redondeado con borde de un píxel.
    pub unsafe fn frame(&self, r: Rc, rad: i32, border: u32, fill: u32) {
        self.round(r, rad, border);
        self.round([r[0] + 1, r[1] + 1, r[2] - 1, r[3] - 1], rad - 1, fill);
    }

    pub unsafe fn text(&self, font: HFONT, color: u32, t: &str, [left, top, right, bottom]: Rc, fmt: u32) {
        if t.is_empty() {
            return; // DrawTextW lee memoria inválida con el puntero de un Vec vacío
        }
        let v: Vec<u16> = t.encode_utf16().collect();
        SelectObject(self.dc, font);
        SetTextColor(self.dc, color);
        let one = if fmt & DT_WORDBREAK != 0 { 0 } else { DT_SINGLELINE };
        DrawTextW(self.dc, v.as_ptr(), v.len() as i32, &mut RECT { left, top, right, bottom }, fmt | one | DT_NOPREFIX);
    }

    pub unsafe fn width(&self, font: HFONT, t: &str) -> i32 {
        let v: Vec<u16> = t.encode_utf16().collect();
        let mut sz = std::mem::zeroed();
        SelectObject(self.dc, font);
        GetTextExtentPoint32W(self.dc, if v.is_empty() { null() } else { v.as_ptr() }, v.len() as i32, &mut sz);
        sz.cx
    }

    pub unsafe fn icon(&self, h: windows_sys::Win32::UI::WindowsAndMessaging::HICON, x: i32, y: i32, size: i32) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL};
        DrawIconEx(self.dc, x, y, h, size, size, 0, null_mut(), DI_NORMAL);
    }
}

/// Mezcla de dos colores; `a` de 0 (solo el fondo) a 256 (solo el nuevo).
fn mix(under: u32, over: u32, a: u32) -> u32 {
    let ch = |s: u32| ((under >> s & 255) * (256 - a) + (over >> s & 255) * a) >> 8 << s;
    ch(16) | ch(8) | ch(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn mezcla() {
        assert_eq!(super::mix(0x102030, 0xFFEEDD, 0), 0x102030);
        assert_eq!(super::mix(0x102030, 0xFFEEDD, 256), 0xFFEEDD);
        assert_eq!(super::mix(0x000000, 0x804020, 128), 0x402010);
    }
}
