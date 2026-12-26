use super::*;
pub fn evaluate(s: &str) -> AppResult<f64> {
    if s.chars().count() > 500 {
        return Err(invalid());
    }
    let input = s.replace('×', "*").replace('÷', "/").replace('−', "-");
    let mut p = Parser(input.trim());
    let (n, _) = p.expr(0, 0)?;
    if p.0.is_empty() {
        Ok(n)
    } else {
        Err(invalid())
    }
}
struct Parser<'a>(&'a str);
impl<'a> Parser<'a> {
    fn take(&mut self, c: char) -> bool {
        if let Some(t) = self.0.strip_prefix(c) {
            self.0 = t.trim_start();
            true
        } else {
            false
        }
    }
    fn token(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let n = self.0.find(|c| !f(c)).unwrap_or(self.0.len());
        let (s, t) = self.0.split_at(n);
        self.0 = t.trim_start();
        s
    }
    fn atom(&mut self, depth: u32) -> AppResult<(f64, bool)> {
        let name = self.token(|c| c.is_ascii_alphabetic());
        if name == "pi" {
            return Ok((std::f64::consts::PI, false));
        }
        if name == "e" {
            return Ok((std::f64::consts::E, false));
        }
        if self.take('(') {
            if depth >= 100 {
                return Err(invalid());
            }
            let (v, p) = self.expr(0, depth + 1)?;
            if !self.take(')') {
                return Err(invalid());
            }
            let x = match name {
                "" => return Ok((v, p)),
                "sqrt" => v.sqrt(),
                "abs" => v.abs(),
                "round" => v.round(),
                "floor" => v.floor(),
                "ceil" => v.ceil(),
                "ln" => v.ln(),
                "log" => v.log10(),
                "sin" => v.sin(),
                "cos" => v.cos(),
                "tan" => v.tan(),
                _ => return Err(invalid()),
            };
            return Ok((finite(x)?, false));
        }
        if !name.is_empty() {
            return Err(invalid());
        }
        let s = self.token(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
        if s.contains(',') {
            let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
            if frac.contains(',')
                || whole
                    .split(',')
                    .enumerate()
                    .any(|(i, g)| if i == 0 { !(1..=3).contains(&g.len()) } else { g.len() != 3 })
            {
                return Err(invalid());
            }
        }
        Ok((finite(s.replace(',', "").parse().map_err(|_| invalid())?)?, false))
    }
    fn expr(&mut self, min: u8, depth: u32) -> AppResult<(f64, bool)> {
        let mut sign = 1.;
        loop {
            if self.take('-') {
                sign = -sign
            } else if !self.take('+') {
                break;
            }
        }
        let (mut x, mut percent) = self.atom(depth)?;
        while self.0.starts_with('%')
            && !self
                .0
                .strip_prefix('%')
                .unwrap_or_default()
                .trim_start()
                .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.' || c == '(')
        {
            self.take('%');
            x /= 100.;
            percent = true
        }
        if self.take('^') {
            x = finite(x.powf(self.expr(3, depth)?.0))?;
            percent = false
        }
        x *= sign;
        while let Some(op) = self.0.chars().next() {
            let prec = match op {
                '+' | '-' => 1,
                '*' | '/' | '%' => 2,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.take(op);
            let (mut y, p) = self.expr(prec + 1, depth)?;
            if p && prec == 1 {
                y *= x
            }
            x = finite(match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                '/' => x / y,
                _ => x % y,
            })?;
            percent = false
        }
        Ok((x, percent))
    }
}
pub fn show(x: f64) -> String {
    if x == 0. {
        return "0".into();
    }
    if !x.is_finite() {
        return "오류".into();
    }
    let sci = format!("{:.14e}", x.abs());
    let (mant, exp) = sci.split_once('e').unwrap_or_default();
    let digits = mant.trim_end_matches('0').trim_end_matches('.');
    let e = exp.parse::<i32>().unwrap_or_default();
    let mut out = if x < 0. { "-".to_owned() } else { String::new() };
    if !(-6..15).contains(&e) {
        return format!("{out}{digits}e{e}");
    }
    let raw = digits.replace('.', "");
    for i in e.min(0)..=(raw.len() as i32 - 1).max(e) {
        if i == e + 1 {
            out.push('.')
        } else if i > e.min(0) && i <= e && (e - i + 1) % 3 == 0 {
            out.push(',')
        }
        out.push(raw.as_bytes().get(i as usize).copied().map(char::from).unwrap_or('0'))
    }
    out
}
