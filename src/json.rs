//! Lector y escritor mínimo de JSON (solo lo que hace falta para hablar con la API).

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Nulo,
    Bool(bool),
    Num(f64),
    Texto(String),
    Lista(Vec<Json>),
    Objeto(Vec<(String, Json)>),
}

impl Json {
    pub fn campo(&self, nombre: &str) -> Option<&Json> {
        match self {
            Json::Objeto(c) => c.iter().find(|(k, _)| k == nombre).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn elemento(&self, i: usize) -> Option<&Json> {
        match self {
            Json::Lista(l) => l.get(i),
            _ => None,
        }
    }

    pub fn texto(&self) -> Option<&str> {
        match self {
            Json::Texto(t) => Some(t),
            _ => None,
        }
    }
}

const PROFUNDIDAD_MAXIMA: usize = 32;

pub fn leer(entrada: &str) -> Option<Json> {
    let mut l = Lector {
        b: entrada.as_bytes(),
        i: 0,
    };
    let v = l.valor(0)?;
    l.espacios();
    (l.i == l.b.len()).then_some(v)
}

struct Lector<'a> {
    b: &'a [u8],
    i: usize,
}

impl Lector<'_> {
    fn espacios(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }

    fn sigue(&mut self, c: u8) -> bool {
        self.espacios();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn palabra(&mut self, p: &str) -> bool {
        if self.b[self.i..].starts_with(p.as_bytes()) {
            self.i += p.len();
            true
        } else {
            false
        }
    }

    fn valor(&mut self, nivel: usize) -> Option<Json> {
        if nivel > PROFUNDIDAD_MAXIMA {
            return None;
        }
        self.espacios();
        match *self.b.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut campos = Vec::new();
                if self.sigue(b'}') {
                    return Some(Json::Objeto(campos));
                }
                loop {
                    self.espacios();
                    let k = self.cadena()?;
                    if !self.sigue(b':') {
                        return None;
                    }
                    campos.push((k, self.valor(nivel + 1)?));
                    if self.sigue(b',') {
                        continue;
                    }
                    return self.sigue(b'}').then_some(Json::Objeto(campos));
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                if self.sigue(b']') {
                    return Some(Json::Lista(items));
                }
                loop {
                    items.push(self.valor(nivel + 1)?);
                    if self.sigue(b',') {
                        continue;
                    }
                    return self.sigue(b']').then_some(Json::Lista(items));
                }
            }
            b'"' => self.cadena().map(Json::Texto),
            b't' => self.palabra("true").then_some(Json::Bool(true)),
            b'f' => self.palabra("false").then_some(Json::Bool(false)),
            b'n' => self.palabra("null").then_some(Json::Nulo),
            _ => {
                let ini = self.i;
                while self.i < self.b.len()
                    && matches!(
                        self.b[self.i],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[ini..self.i])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Json::Num)
            }
        }
    }

    fn cuatro(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }

    fn cadena(&mut self) -> Option<String> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(bytes).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'/' => '/',
                        b'\\' => '\\',
                        b'"' => '"',
                        b'u' => {
                            let a = self.cuatro()?;
                            let cp = if (0xD800..0xDC00).contains(&a) {
                                if self.b.get(self.i..self.i + 2) != Some(b"\\u") {
                                    return None;
                                }
                                self.i += 2;
                                let b = self.cuatro()?;
                                if !(0xDC00..0xE000).contains(&b) {
                                    return None;
                                }
                                0x10000 + ((a - 0xD800) << 10) + (b - 0xDC00)
                            } else {
                                a
                            };
                            char::from_u32(cp)?
                        }
                        _ => return None,
                    };
                    let mut tmp = [0u8; 4];
                    bytes.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
                }
                _ => bytes.push(c),
            }
        }
    }
}

/// Texto escapado y entre comillas, listo para meter en un JSON.
pub fn cadena(t: &str) -> String {
    let mut s = String::with_capacity(t.len() + 2);
    s.push('"');
    for c in t.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c if (c as u32) < 0x20 => s.push_str(&format!("\\u{:04x}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_lo_basico() {
        let j = leer(r#" {"a": [1, 2.5, "x\n\u00e1\ud83d\ude00"], "b": {"c": null, "d": true}} "#)
            .unwrap();
        assert_eq!(j.campo("a").unwrap().elemento(0), Some(&Json::Num(1.0)));
        assert_eq!(
            j.campo("a").unwrap().elemento(2).unwrap().texto(),
            Some("x\ná😀")
        );
        assert_eq!(j.campo("b").unwrap().campo("d"), Some(&Json::Bool(true)));
    }

    #[test]
    fn rechaza_lo_roto() {
        for malo in ["", "{", "[1,", r#"{"a" 1}"#, r#""abc"#, "{} x", r#""\q""#] {
            assert!(leer(malo).is_none(), "{malo}");
        }
        let profundo = "[".repeat(100) + &"]".repeat(100);
        assert!(leer(&profundo).is_none());
    }

    #[test]
    fn escribe_y_vuelve() {
        let t = "hola \"mundo\"\n\\ \u{1} ñ";
        assert_eq!(leer(&cadena(t)).unwrap().texto(), Some(t));
    }
}
