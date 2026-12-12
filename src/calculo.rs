//! Cuentas simples: «cuánto es 2 más 2», «(3+4)*5», «diez por tres».

const PEDIDOS: &[&str] = &[
    "cuanto es ",
    "cuanto s ",
    "cuanto da ",
    "cuanto son ",
    "cuanto sale ",
    "cuanto vale ",
    "cuanto seria ",
    "calcula ",
    "calcular ",
    "calculame ",
    "resolve ",
    "decime ",
    "cual es ",
];

/// `None` si no parece una cuenta.
pub fn responder(normal: &str) -> Option<String> {
    let normal = normal.trim().trim_end_matches('?').trim();
    let cuenta = match PEDIDOS.iter().find_map(|p| normal.strip_prefix(p)) {
        Some(resto) => resto.to_string(),
        None if normal.starts_with("suma ") => normal[5..].replace(" y ", " mas "),
        None if normal.starts_with("multiplica ") => normal[11..].replace(" y ", " por "),
        None if empieza_como_cuenta(normal) => normal.to_string(),
        None => return None,
    };
    let expresion = traducir(&cuenta)?;
    // Un número solo no es una cuenta.
    if !expresion.contains(['+', '-', '*', '/', '^', '%', '√']) {
        return None;
    }
    match evaluar(&expresion)? {
        Some(v) if v.is_finite() => Some(format!("Da {}.", formato(v))),
        _ => Some(
            "Eso no se puede calcular (¿dividís por cero, o raíz de un negativo?).".to_string(),
        ),
    }
}

fn empieza_como_cuenta(normal: &str) -> bool {
    normal.starts_with(|c: char| c.is_ascii_digit() || c == '(')
        || normal.starts_with("raiz ")
        || normal
            .strip_prefix("el ")
            .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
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
    let texto = texto.replace(',', ".").replace('%', " % ");
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    let mut salida = String::new();
    let mut i = 0;
    while i < palabras.len() {
        let p = palabras[i];
        let sig = palabras.get(i + 1).copied().unwrap_or("");
        let (simbolo, salto): (&str, usize) = match p {
            "mas" => ("+", 1),
            "menos" => ("-", 1),
            // «dividido por»: el «por» sobra.
            "dividido" | "sobre" | "entre" => ("/", if sig == "por" { 2 } else { 1 }),
            "por" if sig == "ciento" => ("%", 2),
            "por" | "x" => ("*", 1),
            "raiz" => ("√", if sig == "cuadrada" { 3 } else { 2 }),
            "al" if sig == "cuadrado" => ("^2", 2),
            "al" if sig == "cubo" => ("^3", 2),
            "elevado" => ("^", if sig == "a" { 2 } else { 1 }),
            "a" if sig == "la" => ("^", 2),
            "de" if salida.trim_end().ends_with('%') => ("*", 1),
            // «el 20 % de 300», «la raíz de 9»
            "el" | "la" if i == 0 => ("", 1),
            otra => (numero(otra).unwrap_or(otra), 1),
        };
        // «raíz cuadrada de»: el «de» se salta con el salto de arriba;
        // si faltaba, no pasa nada.
        let salto = if p == "raiz" && sig == "cuadrada" && palabras.get(i + 2) != Some(&"de") {
            2
        } else if p == "raiz" && sig != "cuadrada" && sig != "de" {
            1
        } else {
            salto
        };
        salida.push_str(simbolo);
        salida.push(' ');
        i += salto;
    }
    salida
        .chars()
        .all(|c| c.is_ascii_digit() || " .+-*/()^%√".contains(c))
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
        let mut total = self.potencia()?;
        while let Some(op @ ('*' | '/')) = self.mirar() {
            self.i += 1;
            let otro = self.potencia()?;
            total = match (total, otro) {
                (Some(a), Some(b)) if op == '*' => Some(a * b),
                (Some(a), Some(b)) if b != 0.0 => Some(a / b),
                _ => None,
            };
        }
        Some(total)
    }

    fn potencia(&mut self) -> Option<Option<f64>> {
        let base = self.factor()?;
        if self.mirar() != Some('^') {
            return Some(base);
        }
        self.i += 1;
        let exponente = self.potencia()?;
        Some(match (base, exponente) {
            (Some(a), Some(b)) => Some(a.powf(b)),
            _ => None,
        })
    }

    fn factor(&mut self) -> Option<Option<f64>> {
        match self.mirar()? {
            '√' => {
                self.i += 1;
                Some(self.factor()?.filter(|v| *v >= 0.0).map(f64::sqrt))
            }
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
                let mut v: f64 = texto.parse().ok()?;
                while self.mirar() == Some('%') {
                    self.i += 1;
                    v /= 100.0;
                }
                Some(Some(v))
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
        assert_eq!(responder("7 mas 7").as_deref(), Some("Da 14."));
        assert_eq!(responder("cuanto s 7 mas 7").as_deref(), Some("Da 14."));
        assert_eq!(
            responder("cual es la raiz cuadrada de 144").as_deref(),
            Some("Da 12.")
        );
        assert_eq!(responder("raiz de 81").as_deref(), Some("Da 9."));
        assert_eq!(
            responder("cuanto es 5 al cuadrado").as_deref(),
            Some("Da 25.")
        );
        assert_eq!(responder("2 elevado a 10").as_deref(), Some("Da 1024."));
        assert_eq!(
            responder("cuanto es el 20% de 300").as_deref(),
            Some("Da 60.")
        );
        assert_eq!(
            responder("el 15 por ciento de 200").as_deref(),
            Some("Da 30.")
        );
        assert_eq!(responder("suma 3 y 4").as_deref(), Some("Da 7."));
        assert!(responder("raiz cuadrada de -4")
            .unwrap()
            .contains("negativo"));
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
