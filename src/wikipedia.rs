//! Búsqueda en un archivo `wikipedia.bin` (lo arma `tools/wiki_construir.py`).
//! El archivo se lee de a pedazos con el disco: en memoria solo quedan las
//! tablas de palabras y de títulos.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// Palabras que no ayudan a encontrar nada (las mismas que en el constructor).
const PARADAS: &[&str] = &[
    "a", "al", "algo", "algunas", "algunos", "ante", "antes", "aquel", "aquella", "aqui", "asi",
    "aun", "aunque", "bajo", "cada", "como", "con", "contra", "cual", "cuales", "cuando", "de",
    "del", "desde", "donde", "dos", "e", "el", "ella", "ellas", "ellos", "en", "entre", "era",
    "eran", "es", "esa", "esas", "ese", "eso", "esos", "esta", "estaba", "estan", "este", "esto",
    "estos", "fue", "fueron", "ha", "han", "hasta", "hay", "la", "las", "le", "les", "lo", "los",
    "mas", "me", "mi", "mis", "mucho", "muy", "ni", "no", "nos", "o", "otra", "otras", "otro",
    "otros", "para", "pero", "por", "porque", "que", "se", "sea", "segun", "ser", "si", "sin",
    "sobre", "su", "sus", "tambien", "tan", "tanto", "te", "tiene", "tienen", "todo", "tras", "tu",
    "tus", "un", "una", "uno", "unos", "y", "ya", "the", "of", "and",
];

/// Cuántas entradas de una palabra se miran como máximo (las primeras son
/// de los artículos más importantes).
const MAX_POSTINGS: usize = 40_000;

pub struct Wikipedia {
    archivo: File,
    docs: usize,
    o_idx: u64,
    o_docs: u64,
    o_post: u64,
    terminos: Vec<(u32, u32, u32)>,
    titulos: Vec<(u64, u32)>,
    pesos: [f32; N_PESOS],
}

/// Cuántos números regulan el orden de los resultados.
pub const N_PESOS: usize = 9;

/// Los valores con los que se ordenan los resultados (ver `buscar`): bonus de
/// título, título exacto, título sin paréntesis, potencia de la cobertura, peso y
/// potencia de la importancia, título exacto entre los mejores, artículos con
/// aclaración, artículos de personas ante un «quién».
pub const PESOS_BASE: [f32; N_PESOS] = [2.0, 100.0, 4.0, 2.0, 3.0, 6.0, 1.2, 0.75, 1.8];

pub struct Articulo {
    pub titulo: String,
    pub intro: String,
    /// Qué tan bien calza con lo preguntado (solo sirve para comparar).
    pub puntaje: f32,
}

/// Quita la s o es final: «dinosaurios» encuentra «dinosaurio».
fn raiz(w: &str) -> &str {
    let b = w.as_bytes();
    // «redes» → «red», pero «borges» → «borge» (no es plural de «borg»).
    if b.len() > 4 && w.ends_with("es") && b"lrndzs".contains(&b[b.len() - 3]) {
        &w[..w.len() - 2]
    } else if w.chars().count() > 3 && w.ends_with('s') {
        &w[..w.len() - 1]
    } else {
        w
    }
}

fn fnv32(s: &str) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in s.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h
}

fn fnv64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Palabras en minúsculas y sin acentos (la ñ se conserva), igual que el constructor.
pub fn palabras(texto: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut actual = String::new();
    for c in texto.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            otra => otra,
        };
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == 'ñ' {
            actual.push(c);
        } else if !actual.is_empty() {
            v.push(std::mem::take(&mut actual));
        }
    }
    if !actual.is_empty() {
        v.push(actual);
    }
    v
}

fn u32_en(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn u64_en(b: &[u8], i: usize) -> u64 {
    let mut x = [0u8; 8];
    x.copy_from_slice(&b[i..i + 8]);
    u64::from_le_bytes(x)
}

impl Wikipedia {
    pub fn abrir(ruta: &Path) -> io::Result<Wikipedia> {
        let mut archivo = File::open(ruta)?;
        let malo = || io::Error::new(io::ErrorKind::InvalidData, "wikipedia.bin está dañado");
        let mut cab = [0u8; 64];
        archivo.read_exact(&mut cab)?;
        if &cab[..4] != b"VPW1" {
            return Err(malo());
        }
        let (docs, n_terminos, n_titulos) = (
            u32_en(&cab, 4) as usize,
            u32_en(&cab, 8) as usize,
            u32_en(&cab, 12) as usize,
        );
        let (o_idx, o_docs, o_terminos, o_post, o_titulos) = (
            u64_en(&cab, 20),
            u64_en(&cab, 28),
            u64_en(&cab, 36),
            u64_en(&cab, 44),
            u64_en(&cab, 52),
        );
        let mut leer_tabla = |desde: u64, n: usize, ancho: usize| -> io::Result<Vec<u8>> {
            archivo.seek(SeekFrom::Start(desde))?;
            let mut b = vec![0u8; n * ancho];
            archivo.read_exact(&mut b).map_err(|_| malo())?;
            Ok(b)
        };
        let t = leer_tabla(o_terminos, n_terminos, 12)?;
        let terminos = (0..n_terminos)
            .map(|i| {
                (
                    u32_en(&t, i * 12),
                    u32_en(&t, i * 12 + 4),
                    u32_en(&t, i * 12 + 8),
                )
            })
            .collect();
        let t = leer_tabla(o_titulos, n_titulos, 12)?;
        let titulos = (0..n_titulos)
            .map(|i| (u64_en(&t, i * 12), u32_en(&t, i * 12 + 8)))
            .collect();
        Ok(Wikipedia {
            archivo,
            docs,
            o_idx,
            o_docs,
            o_post,
            terminos,
            titulos,
            pesos: PESOS_BASE,
        })
    }

    pub fn con_pesos(&mut self, p: [f32; N_PESOS]) {
        self.pesos = p;
    }

    pub fn cantidad(&self) -> usize {
        self.docs
    }

    fn documento(&mut self, id: u32) -> io::Result<Articulo> {
        let mut b = [0u8; 4];
        self.archivo
            .seek(SeekFrom::Start(self.o_idx + u64::from(id) * 4))?;
        self.archivo.read_exact(&mut b)?;
        let desde = self.o_docs + u64::from(u32::from_le_bytes(b));
        self.archivo.seek(SeekFrom::Start(desde))?;
        let mut cab = [0u8; 2];
        self.archivo.read_exact(&mut cab)?;
        let mut titulo = vec![0u8; usize::from(cab[1])];
        self.archivo.read_exact(&mut titulo)?;
        let mut largo = [0u8; 2];
        self.archivo.read_exact(&mut largo)?;
        let mut intro = vec![0u8; usize::from(u16::from_le_bytes(largo))];
        self.archivo.read_exact(&mut intro)?;
        Ok(Articulo {
            titulo: String::from_utf8_lossy(&titulo).into_owned(),
            intro: quitar_aviso(&String::from_utf8_lossy(&intro)),
            puntaje: 0.0,
        })
    }

    fn postings(&mut self, desde: u32, cantidad: u32) -> io::Result<Vec<u32>> {
        let n = (cantidad as usize).min(MAX_POSTINGS);
        self.archivo
            .seek(SeekFrom::Start(self.o_post + u64::from(desde) * 4))?;
        let mut b = vec![0u8; n * 4];
        self.archivo.read_exact(&mut b)?;
        Ok((0..n).map(|i| u32_en(&b, i * 4)).collect())
    }

    /// Los artículos que mejor responden a `consulta`, el mejor primero.
    pub fn buscar(
        &mut self,
        consulta: &str,
        cuantos: usize,
        persona: bool,
    ) -> io::Result<Vec<Articulo>> {
        let todas = palabras(consulta);
        let utiles: Vec<&str> = {
            let mut v: Vec<&str> = todas
                .iter()
                .filter(|p| !PARADAS.contains(&p.as_str()))
                .map(|p| raiz(p))
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        if utiles.is_empty() || self.docs == 0 {
            return Ok(Vec::new());
        }
        let w = self.pesos;
        let mut puntaje: HashMap<u32, (f32, usize)> = HashMap::new();
        for p in &utiles {
            let h = fnv32(p);
            let Ok(i) = self.terminos.binary_search_by_key(&h, |t| t.0) else {
                continue;
            };
            let (_, desde, cantidad) = self.terminos[i];
            let idf = (1.0 + self.docs as f32 / cantidad as f32).ln();
            for e in self.postings(desde, cantidad)? {
                let (doc, en_titulo) = (e >> 1, e & 1);
                let x = puntaje.entry(doc).or_insert((0.0, 0));
                x.0 += idf * (1.0 + w[0] * en_titulo as f32);
                x.1 += 1;
            }
        }
        // Un título igual a lo preguntado gana de lejos; si solo coincide el
        // título sin el paréntesis, suma menos (puede haber varios significados).
        let clave = todas.join(" ");
        let k = fnv64(&clave);
        let primero = self.titulos.partition_point(|t| t.0 < k);
        if let Some(t) = self.titulos.get(primero).filter(|t| t.0 == k) {
            puntaje.entry(t.1).or_insert((0.0, 0)).0 += w[1];
        }
        let k = fnv64(&format!("~{clave}"));
        let primero = self.titulos.partition_point(|t| t.0 < k);
        let base: Vec<u32> = self.titulos[primero..]
            .iter()
            .take_while(|t| t.0 == k)
            .take(5)
            .map(|t| t.1)
            .collect();
        for doc in base {
            puntaje.entry(doc).or_insert((0.0, 0)).0 += w[2];
        }

        let n = utiles.len() as f32;
        let total = self.docs as f32;
        let mut orden: Vec<(f32, u32)> = puntaje
            .into_iter()
            .map(|(doc, (p, coincide))| {
                let cobertura = (coincide as f32 / n).min(1.0);
                // Los documentos van de más a menos importantes.
                let rango = 1.0 - doc as f32 / total;
                let importancia = 1.0 + w[4] * rango.powf(w[5]);
                (p * cobertura.powf(w[3]) * importancia, doc)
            })
            .collect();
        orden.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        orden.truncate(20);

        // Entre los mejores, un título que es justo lo preguntado vale más
        // que uno con muchas palabras de más.
        let mut candidatos = Vec::new();
        for (p, doc) in orden {
            let mut articulo = self.documento(doc)?;
            let sin_parentesis = articulo.titulo.split(" (").next().unwrap_or("");
            let mut titulo: Vec<String> = palabras(sin_parentesis)
                .into_iter()
                .filter(|w| !PARADAS.contains(&w.as_str()))
                .map(|w| raiz(&w).to_string())
                .collect();
            titulo.sort_unstable();
            titulo.dedup();
            let comunes = titulo
                .iter()
                .filter(|w| utiles.contains(&w.as_str()))
                .count() as f32;
            let factor = if titulo.iter().map(String::as_str).eq(utiles.iter().copied()) {
                w[6]
            } else {
                0.7 + 0.3 * comunes / titulo.len().max(1) as f32
            };
            // Los artículos con aclaración entre paréntesis son casos particulares.
            let particular = if articulo.titulo.contains(" (") {
                w[7]
            } else {
                1.0
            };
            // Ante un «quién», valen más los artículos que describen a una persona.
            let de_persona = if persona && parece_persona(&articulo.intro) {
                w[8]
            } else {
                1.0
            };
            articulo.puntaje = p * factor * particular * de_persona;
            candidatos.push((articulo.puntaje, articulo));
        }
        candidatos.sort_by(|a, b| b.0.total_cmp(&a.0));
        Ok(candidatos.into_iter().take(cuantos).map(|c| c.1).collect())
    }
}

/// Saca del comienzo los avisos de redirección («X redirige aquí. Para otras
/// acepciones, véase…»), que no son parte de la definición.
fn quitar_aviso(t: &str) -> String {
    const MARCAS: &[&str] = &["redirig", "véase", "vease", "desambiguación", "Para otr"];
    let mut resto = t;
    for _ in 0..3 {
        let Some(fin) = resto.find(". ") else { break };
        let frase = &resto[..fin];
        if frase.chars().count() < 300 && MARCAS.iter().any(|m| frase.contains(m)) {
            resto = resto[fin + 2..].trim_start();
        } else {
            break;
        }
    }
    resto.to_string()
}

/// Una introducción que arranca con fechas de vida y dice «fue un/una»…
fn parece_persona(intro: &str) -> bool {
    let inicio: String = intro.chars().take(160).collect();
    let anio = inicio
        .split(|c: char| !c.is_ascii_digit())
        .any(|n| n.len() == 4 && matches!(n.as_bytes()[0], b'1' | b'2'));
    let resto: String = intro.chars().take(320).collect();
    anio && ["fue un", "fue una", "es un", "es una", "nació", "nacio"]
        .iter()
        .any(|m| resto.contains(m))
}

/// De una pregunta («qué es una red neuronal») saca de qué se trata.
pub fn tema(pregunta: &str) -> String {
    const FORMULAS: &[&str] = &[
        "busca en wikipedia ",
        "buscar en wikipedia ",
        "explicame que es ",
        "decime que es ",
        "me decis que es ",
        "sabes que es ",
        "que es lo que es ",
        "cual es la capital de ",
        "cual es el significado de ",
        "cuantos habitantes tiene ",
        "que quiere decir ",
        "que significa ",
        "que paso en ",
        "por que ocurre ",
        "por que ocurren ",
        "por que pasa ",
        "por que sucede ",
        "porque ocurre ",
        "porque ocurren ",
        "porque pasa ",
        "porque sucede ",
        "como funciona ",
        "como funcionan ",
        "como se forma ",
        "como se forman ",
        "como se produce ",
        "como se produce ",
        "para que sirve ",
        "para que sirven ",
        "cuanto mide ",
        "cuanto pesa ",
        "que son ",
        "que es ",
        "quienes fueron ",
        "quienes son ",
        "quien fue ",
        "quien es ",
        "contame sobre ",
        "contame de ",
        "hablame sobre ",
        "hablame de ",
        "cuentame de ",
        "informacion sobre ",
        "informacion de ",
        "explicame ",
        "definicion de ",
        "defini ",
        "wikipedia ",
        "wiki ",
    ];
    let mut t = palabras(pregunta).join(" ") + " ";
    for f in FORMULAS {
        if let Some(resto) = t.strip_prefix(f) {
            t = resto.to_string();
            break;
        }
    }
    let mut p: Vec<&str> = t.split_whitespace().collect();
    while p.len() > 1
        && matches!(
            p[0],
            "el" | "la" | "los" | "las" | "un" | "una" | "unos" | "unas"
        )
    {
        p.remove(0);
    }
    let t = p.join(" ");
    // Palabras sueltas muy comunes cuyo artículo se llama distinto.
    match t.as_str() {
        "humano" | "humanos" | "ser humano" | "seres humanos" => "homo sapiens".to_string(),
        _ => t,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::path::PathBuf;

    fn mini() -> Wikipedia {
        let ruta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/datos/wiki_mini.bin");
        Wikipedia::abrir(&ruta).expect("falta tests/datos/wiki_mini.bin")
    }

    #[test]
    fn saca_el_tema() {
        assert_eq!(tema("¿Por qué ocurre la lluvia?"), "lluvia");
        assert_eq!(tema("como funciona un volcan"), "volcan");
        assert_eq!(tema("¿Qué es una red neuronal?"), "red neuronal");
        assert_eq!(tema("quién fue San Martín"), "san martin");
        assert_eq!(tema("cuál es la capital de Francia?"), "francia");
        assert_eq!(tema("wiki fotosíntesis"), "fotosintesis");
        assert_eq!(tema("contame sobre los andes"), "andes");
    }

    #[test]
    fn saca_los_avisos_de_redireccion() {
        let t = "«Humano» redirige aquí. Para otras acepciones, véase Humano (desambiguación). El Homo sapiens es una especie.";
        assert_eq!(quitar_aviso(t), "El Homo sapiens es una especie.");
        assert_eq!(quitar_aviso("La lluvia es agua."), "La lluvia es agua.");
    }

    #[test]
    fn encuentra_por_titulo_y_por_palabras() {
        let mut w = mini();
        assert_eq!(w.cantidad(), 9);
        let r = w
            .buscar(&tema("¿qué es una red neuronal?"), 3, false)
            .unwrap();
        assert_eq!(r[0].titulo, "Red neuronal artificial");
        assert!(r[0].intro.contains("modelo computacional"));

        let r = w.buscar(&tema("quién fue san martín"), 3, true).unwrap();
        assert_eq!(r[0].titulo, "José de San Martín");

        // Entre varios significados gana el más importante, y sin restos de plantillas.
        let r = w.buscar("san martin", 3, true).unwrap();
        assert_eq!(r[0].titulo, "José de San Martín");
        assert!(r.iter().all(|a| !a.intro.contains("{{")));

        // El plural encuentra el singular, y el título corto gana al largo.
        let r = w
            .buscar(&tema("¿qué eran los dinosaurios?"), 3, false)
            .unwrap();
        assert_eq!(r[0].titulo, "Dinosaurio");

        let r = w.buscar("fotosintesis", 3, false).unwrap();
        assert_eq!(r[0].titulo, "Fotosíntesis");

        // Por el título sin el paréntesis, y con el otro significado cerca.
        let r = w.buscar("mercurio", 3, false).unwrap();
        assert!(r.len() >= 2);
        assert!(r.iter().take(2).all(|a| a.titulo.starts_with("Mercurio")));

        // Con palabras del texto, no solo del título.
        let r = w.buscar("capital paris", 3, false).unwrap();
        assert_eq!(r[0].titulo, "Francia");
    }

    #[test]
    fn no_inventa() {
        let mut w = mini();
        assert!(w.buscar("zzzqwx", 3, false).unwrap().is_empty());
        assert!(w.buscar("el de la", 3, false).unwrap().is_empty());
        // La lista descartada no está.
        assert!(w.buscar("lista de cosas", 3, false).unwrap().is_empty());
    }

    #[test]
    fn archivo_dañado() {
        let ruta = std::env::temp_dir().join(format!("velin-mal-{}.bin", std::process::id()));
        std::fs::write(&ruta, b"no es un indice").unwrap();
        assert!(Wikipedia::abrir(&ruta).is_err());
        std::fs::remove_file(ruta).unwrap();
    }
}
