//! La parte que aprende: intenciones, ejemplos y memoria de correcciones.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::orden::normalizar;
use crate::red::{rasgos, Red};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intencion {
    Abrir,
    Buscar,
    Ordenar,
    Deshacer,
    Saludo,
    Gracias,
    Identidad,
    Nada,
}

pub const TODAS: [(Intencion, &str); 8] = [
    (Intencion::Abrir, "abrir"),
    (Intencion::Buscar, "buscar"),
    (Intencion::Ordenar, "ordenar"),
    (Intencion::Deshacer, "deshacer"),
    (Intencion::Saludo, "saludo"),
    (Intencion::Gracias, "gracias"),
    (Intencion::Identidad, "identidad"),
    (Intencion::Nada, "nada"),
];

const BASE: &str = include_str!("ejemplos.txt");

pub struct Cerebro {
    memoria: Option<PathBuf>,
    /// Se entrena recién cuando hace falta.
    red: Option<Red>,
}

impl Cerebro {
    pub fn nuevo(memoria: Option<PathBuf>) -> Cerebro {
        Cerebro { memoria, red: None }
    }

    pub fn memoria(&self) -> Option<&Path> {
        self.memoria.as_deref()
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
        let Some(ruta) = &self.memoria else {
            return Err(io::Error::other("no sé dónde guardar la memoria"));
        };
        if let Some(carpeta) = ruta.parent() {
            fs::create_dir_all(carpeta)?;
        }
        let nombre = TODAS
            .iter()
            .find(|t| t.0 == intencion)
            .map_or("nada", |t| t.1);
        let mut archivo = OpenOptions::new().create(true).append(true).open(ruta)?;
        writeln!(archivo, "{nombre}|{}", limpiar(frase))?;
        self.red = None;
        Ok(())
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
        let clase = TODAS.iter().position(|t| t.1 == nombre)?;
        Some((clase, limpiar(frase)))
    })
}

fn entrenar(memoria: Option<&Path>) -> Red {
    let mut ejemplos: Vec<_> = leer(BASE).map(|(c, f)| (rasgos(&f), c)).collect();
    if let Some(texto) = memoria.and_then(|r| fs::read_to_string(r).ok()) {
        // Si la misma frase se enseñó dos veces, vale la última.
        let ultimas: BTreeMap<String, usize> = leer(&texto).map(|(c, f)| (f, c)).collect();
        for (frase, clase) in ultimas {
            // Lo que enseñaste vos pesa triple.
            let x = rasgos(&frase);
            ejemplos.extend(std::iter::repeat_n((x, clase), 3));
        }
    }
    Red::entrenar(&ejemplos, TODAS.len())
}

#[cfg(test)]
mod pruebas;
