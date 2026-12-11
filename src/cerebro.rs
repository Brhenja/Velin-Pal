//! La parte que aprende: intenciones, ejemplos y memoria de correcciones.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::orden::normalizar;
use crate::red::{rasgos, Red, ENTRADAS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intencion {
    Abrir,
    Buscar,
    Ordenar,
    Deshacer,
    Saludo,
    Estado,
    Gracias,
    Despedida,
    Identidad,
    Capacidades,
    Chiste,
    Queja,
    Internet,
    Hora,
    Fecha,
    Nada,
}

pub const TODAS: [(Intencion, &str); 16] = [
    (Intencion::Abrir, "abrir"),
    (Intencion::Buscar, "buscar"),
    (Intencion::Ordenar, "ordenar"),
    (Intencion::Deshacer, "deshacer"),
    (Intencion::Saludo, "saludo"),
    (Intencion::Estado, "estado"),
    (Intencion::Gracias, "gracias"),
    (Intencion::Despedida, "despedida"),
    (Intencion::Identidad, "identidad"),
    (Intencion::Capacidades, "capacidades"),
    (Intencion::Chiste, "chiste"),
    (Intencion::Queja, "queja"),
    (Intencion::Internet, "internet"),
    (Intencion::Hora, "hora"),
    (Intencion::Fecha, "fecha"),
    (Intencion::Nada, "nada"),
];

const BASE: &str = include_str!("ejemplos.txt");
/// Marca de una línea «olvidar|frase» en la memoria.
const OLVIDAR: usize = usize::MAX;

pub struct Cerebro {
    memoria: Option<PathBuf>,
    /// Se entrena (o se carga) recién cuando hace falta.
    red: Option<Red>,
}

impl Cerebro {
    pub fn nuevo(memoria: Option<PathBuf>) -> Cerebro {
        Cerebro { memoria, red: None }
    }

    /// Intenciones posibles, de la más a la menos probable.
    pub fn pensar(&mut self, frase: &str) -> Vec<(Intencion, f32)> {
        let memoria = self.memoria.as_deref();
        let red = self.red.get_or_insert_with(|| entrenar(memoria));
        let mut p: Vec<(Intencion, f32)> = TODAS
            .iter()
            .map(|t| t.0)
            .zip(red.predecir(&rasgos(&limpiar(frase))))
            .collect();
        p.sort_by(|a, b| b.1.total_cmp(&a.1));
        p
    }

    /// Anota una corrección. Solo agrega al final: nunca pisa lo anterior.
    pub fn aprender(&mut self, frase: &str, intencion: Intencion) -> io::Result<()> {
        let nombre = TODAS
            .iter()
            .find(|t| t.0 == intencion)
            .map_or("nada", |t| t.1);
        self.anotar(nombre, frase)
    }

    fn anotar(&mut self, nombre: &str, frase: &str) -> io::Result<()> {
        let Some(ruta) = &self.memoria else {
            return Err(io::Error::other("no sé dónde guardar la memoria"));
        };
        if let Some(carpeta) = ruta.parent() {
            fs::create_dir_all(carpeta)?;
        }
        let mut archivo = OpenOptions::new().create(true).append(true).open(ruta)?;
        writeln!(archivo, "{nombre}|{}", limpiar(frase))?;
        self.red = None;
        Ok(())
    }

    /// Lo que se enseñó y sigue vigente, en orden.
    pub fn aprendidas(&self) -> Vec<(String, &'static str)> {
        let texto = self
            .memoria
            .as_deref()
            .and_then(|r| fs::read_to_string(r).ok())
            .unwrap_or_default();
        vigentes(&texto)
            .into_iter()
            .map(|(clase, frase)| (frase, TODAS[clase].1))
            .collect()
    }

    /// Deja de usar lo último que se enseñó (queda anotado, no se borra nada).
    pub fn olvidar_ultima(&mut self) -> io::Result<Option<String>> {
        let Some((frase, _)) = self.aprendidas().pop() else {
            return Ok(None);
        };
        self.anotar("olvidar", &frase)?;
        Ok(Some(frase))
    }
}

fn limpiar(frase: &str) -> String {
    normalizar(frase)
        .split(|c: char| c.is_whitespace() || "¿?¡!,;:\"'«»|".contains(c))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn leer(texto: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    texto.lines().filter_map(|linea| {
        let (nombre, frase) = linea.split_once('|')?;
        let clase = if nombre == "olvidar" {
            OLVIDAR
        } else {
            TODAS.iter().position(|t| t.1 == nombre)?
        };
        Some((clase, limpiar(frase)))
    })
}

/// Si una frase se enseñó más de una vez vale la última, y «olvidar» la quita.
fn vigentes(texto: &str) -> Vec<(usize, String)> {
    let mut v: Vec<(usize, String)> = Vec::new();
    for (clase, frase) in leer(texto) {
        v.retain(|(_, f)| *f != frase);
        if clase != OLVIDAR {
            v.push((clase, frase));
        }
    }
    v
}

/// Frases sin sentido para que lo desconocido tienda a «nada».
fn ruido() -> Vec<String> {
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut siguiente = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    (0..40)
        .map(|_| {
            let palabras = 1 + siguiente() % 3;
            (0..palabras)
                .map(|_| {
                    let largo = 3 + siguiente() % 6;
                    (0..largo)
                        .map(|_| (b'a' + (siguiente() % 26) as u8) as char)
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// FNV-1a de todo lo que influye en el entrenamiento.
fn huella(memoria: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let datos = [
        b"red-v3".as_slice(),
        &(ENTRADAS as u32).to_le_bytes(),
        BASE.as_bytes(),
        memoria.as_bytes(),
    ];
    for byte in datos.iter().flat_map(|d| d.iter()) {
        h = (h ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn entrenar(memoria: Option<&Path>) -> Red {
    let texto = memoria
        .and_then(|r| fs::read_to_string(r).ok())
        .unwrap_or_default();
    let huella = huella(&texto);
    let cache = memoria.and_then(|r| r.parent()).map(|c| c.join("red.bin"));

    if let Some(bytes) = cache.as_deref().and_then(|c| fs::read(c).ok()) {
        if bytes.len() > 8 && bytes[..8] == huella.to_le_bytes() {
            if let Some(red) = Red::de_bytes(&bytes[8..], TODAS.len()) {
                return red;
            }
        }
    }

    let nada = TODAS.len() - 1;
    let mut ejemplos: Vec<_> = leer(BASE).map(|(c, f)| (rasgos(&f), c)).collect();
    ejemplos.extend(ruido().iter().map(|f| (rasgos(f), nada)));
    for (clase, frase) in vigentes(&texto) {
        // Lo que enseñaste vos pesa triple.
        let x = rasgos(&frase);
        ejemplos.extend(std::iter::repeat_n((x, clase), 3));
    }
    let red = Red::entrenar(&ejemplos, TODAS.len());

    if let Some(cache) = cache {
        let mut bytes = huella.to_le_bytes().to_vec();
        bytes.extend(red.a_bytes());
        let _ = fs::write(cache, bytes); // Si no se puede, se entrena de nuevo.
    }
    red
}

#[cfg(test)]
mod pruebas;
