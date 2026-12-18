//! Calculadora de la barra: + - * x / % ^ y paréntesis, con punto o coma decimal.

/// Resultado si el texto es una operación (hace falta al menos un operador entre números).
pub fn eval(s: &str) -> Option<f64> {
    let b: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if b.is_empty()
        || !b.iter().all(|c| b"0123456789.,+-*x/%^()".contains(c))
        || !b.iter().skip(1).any(|c| b"+-*x/%^".contains(c))
    {
        return None;
    }
    let mut p = P { b: &b, i: 0 };
    let v = p.expr()?;
    (p.i == b.len() && v.is_finite()).then_some(v)
}

/// Sin decimales sobrantes; con coma si el usuario escribió coma.
pub fn format(v: f64, comma: bool) -> String {
    let s = if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    if comma { s.replace('.', ",") } else { s }
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(c @ (b'+' | b'-')) = self.peek() {
            self.i += 1;
            let r = self.term()?;
            v = if c == b'+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        while let Some(c @ (b'*' | b'x' | b'/' | b'%')) = self.peek() {
            self.i += 1;
            let r = self.unary()?;
            v = match c {
                b'/' => v / r,
                b'%' => v % r,
                _ => v * r,
            };
        }
        Some(v)
    }
    fn unary(&mut self) -> Option<f64> {
        if self.peek() == Some(b'-') {
            self.i += 1;
            return Some(-self.unary()?);
        }
        self.pow()
    }
    fn pow(&mut self) -> Option<f64> {
        let base = self.atom()?;
        if self.peek() == Some(b'^') {
            self.i += 1;
            return Some(base.powf(self.unary()?));
        }
        Some(base)
    }
    fn atom(&mut self) -> Option<f64> {
        if self.peek() == Some(b'(') {
            self.i += 1;
            let v = self.expr()?;
            if self.peek() != Some(b')') {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        let st = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9' | b'.' | b',')) {
            self.i += 1;
        }
        std::str::from_utf8(&self.b[st..self.i]).ok()?.replace(',', ".").parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operaciones() {
        assert_eq!(eval("2+3*4"), Some(14.0));
        assert_eq!(eval("-2^2"), Some(-4.0));
        assert_eq!(eval("2^-1"), Some(0.5));
        assert_eq!(eval("(1,5 + 1) x 2"), Some(5.0));
        assert_eq!(eval("10/4"), Some(2.5));
        assert_eq!(eval("2026"), None);
        assert_eq!(eval("-5"), None);
        assert_eq!(eval("5-"), None);
        assert_eq!(eval("informe 2+2"), None);
        assert_eq!(eval("1/0"), None);
        assert_eq!(format(2.5, true), "2,5");
        assert_eq!(format(14.0, false), "14");
        assert_eq!(format(1.0 / 3.0, false), "0.3333333333");
    }
}
