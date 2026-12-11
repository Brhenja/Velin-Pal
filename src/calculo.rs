//! Cuentas simples: «cuánto es 2 más 2», «(3+4)*5», «diez por tres».

const PEDIDOS: &[&str] = &[
    "cuanto es ",
    "cuanto da ",
    "cuanto son ",
    "cuanto sale ",
    "calcula ",
    "calcular ",
    "calculame ",
];

/// `None` si no parece una cuenta.
pub fn responder(normal: &str) -> Option<String> {
    let cuenta = match PEDIDOS.iter().find_map(|p| normal.strip_prefix(p)) {
        Some(resto) => resto,
        None if normal.starts_with(|c: char| c.is_ascii_digit() || c == '(')
            && normal.contains(['+', '*', '/', '-']) =>
        {
            normal
        }
        None => return None,
    };
    let expresion = traducir(cuenta.trim_end_matches('?'))?;
    match evaluar(&expresion)? {
        Some(v) if v.is_finite() => Some(format!("Da {}.", formato(v))),
        _ => Some("Eso no se puede calcular (¿dividís por cero?).".to_string()),
    }
}

fn numero(palabra: &str) -> Option<&'static str> {
    Some(match palabra {
        "cero" => "0",
        "uno" | "un" => "1",
        "dos" => "2",
        "tres" => "3",
        "cuatro" => "4",
        "cinco" => "5",
        "seis" => "6",
        "siete" => "7",
        "ocho" => "8",
        "nueve" => "9",
        "diez" => "10",
        "once" => "11",
        "doce" => "12",
        "trece" => "13",
        "catorce" => "14",
        "quince" => "15",
        "veinte" => "20",
        "treinta" => "30",
        "cuarenta" => "40",
        "cincuenta" => "50",
        "cien" => "100",
        "mil" => "1000",
        _ => return None,
    })
}

/// Palabras a símbolos. `None` si hay algo que no es parte de una cuenta.
fn traducir(texto: &str) -> Option<String> {
    let mut salida = String::new();
    let mut anterior_division = false;
    for palabra in texto.replace(',', ".").split_whitespace() {
        let simbolo = match palabra {
            "mas" => "+",
            "menos" => "-",
            "por" if anterior_division => {
                anterior_division = false;
                continue;
            }
            "por" | "x" => "*",
            "dividido" | "sobre" | "entre" => "/",
            otra => numero(otra).unwrap_or(otra),
        };
        anterior_division = simbolo == "/";
        salida.push_str(simbolo);
        salida.push(' ');
    }
    salida
        .chars()
        .all(|c| c.is_ascii_digit() || " .+-*/()".contains(c))
        .then_some(salida)
}

/// `Some(None)`: sintaxis correcta pero imposible (división por cero).
fn evaluar(expresion: &str) -> Option<Option<f64>> {
    let letras: Vec<char> = expresion.chars().filter(|c| *c != ' ').collect();
    let mut p = Parser { letras, i: 0 };
    let valor = p.suma()?;
    (p.i == p.letras.len()).then_some(valor)
}

struct Parser {
    letras: Vec<char>,
    i: usize,
}

impl Parser {
    fn mirar(&self) -> Option<char> {
        self.letras.get(self.i).copied()
    }

    fn suma(&mut self) -> Option<Option<f64>> {
        let mut total = self.producto()?;
        while let Some(op @ ('+' | '-')) = self.mirar() {
            self.i += 1;
            let otro = self.producto()?;
            total = match (total, otro) {
                (Some(a), Some(b)) => Some(if op == '+' { a + b } else { a - b }),
                _ => None,
            };
        }
        Some(total)
    }

    fn producto(&mut self) -> Option<Option<f64>> {
        let mut total = self.factor()?;
        while let Some(op @ ('*' | '/')) = self.mirar() {
            self.i += 1;
            let otro = self.factor()?;
            total = match (total, otro) {
                (Some(a), Some(b)) if op == '*' => Some(a * b),
                (Some(a), Some(b)) if b != 0.0 => Some(a / b),
                _ => None,
            };
        }
        Some(total)
    }

    fn factor(&mut self) -> Option<Option<f64>> {
        match self.mirar()? {
            '-' => {
                self.i += 1;
                Some(self.factor()?.map(|v| -v))
            }
            '(' => {
                self.i += 1;
                let v = self.suma()?;
                (self.mirar()? == ')').then(|| self.i += 1)?;
                Some(v)
            }
            _ => {
                let inicio = self.i;
                while self.mirar().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.i += 1;
                }
                let texto: String = self.letras[inicio..self.i].iter().collect();
                texto.parse().ok().map(Some)
            }
        }
    }
}

fn formato(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        let t = format!("{v:.4}");
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn hace_cuentas() {
        assert_eq!(responder("cuanto es 2 mas 2").as_deref(), Some("Da 4."));
        assert_eq!(
            responder("cuanto es dos mas dos?").as_deref(),
            Some("Da 4.")
        );
        assert_eq!(
            responder("cuanto es 10 por 3 menos 5").as_deref(),
            Some("Da 25.")
        );
        assert_eq!(responder("cuanto es (2+3)*4").as_deref(), Some("Da 20."));
        assert_eq!(
            responder("calcula 7 dividido por 2").as_deref(),
            Some("Da 3.5.")
        );
        assert_eq!(responder("2+2*3").as_deref(), Some("Da 8."));
        assert!(responder("cuanto es 1 sobre 0").unwrap().contains("cero"));
    }

    #[test]
    fn ignora_lo_que_no_es_cuenta() {
        assert_eq!(responder("cuanto es el color rojo"), None);
        assert_eq!(responder("cuanto es 1.12.2"), None);
        assert_eq!(responder("hola"), None);
        assert_eq!(responder("7zip"), None);
    }
}
