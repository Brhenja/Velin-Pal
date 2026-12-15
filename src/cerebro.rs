//! La parte que piensa: el modelo entrenado afuera (`modelo.rs`) más una
//! memoria de correcciones tuyas que pesa más que el modelo.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use crate::modelo::{coseno, limpiar, Modelo, CLASES, DIM};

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
    Calculo,
    Animo,
    Saber,
    Nada,
    Ir,
    Listar,
    Pesar,
    CarpetaNueva,
    ArchivoNuevo,
    Sistema,
    Donde,
    Proyecto,
    Nota,
    Temporizador,
    Clave,
    Web,
}

/// En el mismo orden que `modelo::CLASES`.
pub const TODAS: [(Intencion, &str); 31] = [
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
    (Intencion::Calculo, "calculo"),
    (Intencion::Animo, "animo"),
    (Intencion::Saber, "saber"),
    (Intencion::Nada, "nada"),
    (Intencion::Ir, "ir"),
    (Intencion::Listar, "listar"),
    (Intencion::Pesar, "pesar"),
    (Intencion::CarpetaNueva, "carpeta_nueva"),
    (Intencion::ArchivoNuevo, "archivo_nuevo"),
    (Intencion::Sistema, "sistema"),
    (Intencion::Donde, "donde"),
    (Intencion::Proyecto, "proyecto"),
    (Intencion::Nota, "nota"),
    (Intencion::Temporizador, "temporizador"),
    (Intencion::Clave, "clave"),
    (Intencion::Web, "web"),
];

const MODELO: &[u8] = include_bytes!("modelo.bin");
/// Marca de una línea «olvidar|frase» en la memoria.
const OLVIDAR: usize = usize::MAX;
/// Desde este parecido, una frase se trata como la que enseñaste.
const PARECIDO: f32 = 0.93;

pub struct Cerebro {
    memoria: Option<PathBuf>,
    /// Se carga recién cuando hace falta.
    cargado: Option<Cargado>,
}

struct Cargado {
    modelo: Modelo,
    /// Lo que enseñaste: la frase, su resumen y la intención.
    recuerdos: Vec<(String, [f32; DIM], usize)>,
}

impl Cerebro {
    pub fn nuevo(memoria: Option<PathBuf>) -> Cerebro {
        Cerebro {
            memoria,
            cargado: None,
        }
    }

    fn cargar(&mut self) -> &Cargado {
        let memoria = self.memoria.clone();
        self.cargado.get_or_insert_with(|| {
            let modelo = Modelo::de_bytes(MODELO).expect("el modelo incluido está dañado");
            let texto = memoria
                .and_then(|r| fs::read_to_string(r).ok())
                .unwrap_or_default();
            let recuerdos = vigentes(&texto)
                .into_iter()
                .map(|(clase, frase)| {
                    let v = modelo.resumen(&frase);
                    (frase, v, clase)
                })
                .collect();
            Cargado { modelo, recuerdos }
        })
    }

    /// Intenciones posibles, de la más a la menos probable.
    pub fn pensar(&mut self, frase: &str) -> Vec<(Intencion, f32)> {
        let frase = limpiar(frase);
        let c = self.cargar();
        let mut p = c.modelo.predecir(&frase);
        // Lo que ya me corregiste gana sobre mi opinión.
        let v = c.modelo.resumen(&frase);
        let mejor = c
            .recuerdos
            .iter()
            .map(|(f, r, clase)| (if *f == frase { 1.0 } else { coseno(&v, r) }, *clase))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((parecido, clase)) = mejor.filter(|m| m.0 >= PARECIDO) {
            let peso = if parecido >= 0.999 { 1.0 } else { 0.9 };
            for (i, x) in p.iter_mut().enumerate() {
                *x = *x * (1.0 - peso) + if i == clase { peso } else { 0.0 };
            }
        }
        let mut r: Vec<(Intencion, f32)> = TODAS.iter().map(|t| t.0).zip(p).collect();
        r.sort_by(|a, b| b.1.total_cmp(&a.1));
        r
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
        self.cargado = None;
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

    /// Deja de usar la enseñanza número `n` (empezando en 1, como la muestra `aprendido`).
    pub fn olvidar_numero(&mut self, n: usize) -> io::Result<Option<String>> {
        let Some((frase, _)) = n
            .checked_sub(1)
            .and_then(|i| self.aprendidas().into_iter().nth(i))
        else {
            return Ok(None);
        };
        self.anotar("olvidar", &frase)?;
        Ok(Some(frase))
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

fn leer(texto: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    texto.lines().filter_map(|linea| {
        let (nombre, frase) = linea.split_once('|')?;
        let clase = if nombre == "olvidar" {
            OLVIDAR
        } else {
            CLASES.iter().position(|n| *n == nombre)?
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

#[cfg(test)]
mod pruebas;
