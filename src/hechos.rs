//! Grafo de hechos de quien habla: «mi hermano se llama Juan», «vivo en Rosario».
//! Cada hecho es (sujeto, relación, objeto); se guardan en un archivo de texto,
//! uno por línea, que solo se agrega al final (lo último dicho gana).
//! Responde sin el modelo de lenguaje, así que no puede inventar nada.

use crate::orden::normalizar;
use crate::plataforma;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

fn ruta() -> Option<PathBuf> {
    plataforma::carpeta_datos().map(|c| c.join("hechos.txt"))
}

/// Hechos guardados como (relación, objeto); de cada relación, el último.
pub fn todos() -> Vec<(String, String)> {
    let texto = ruta()
        .and_then(|r| fs::read_to_string(r).ok())
        .unwrap_or_default();
    leer(&texto)
}

fn leer(texto: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    for l in texto.lines() {
        let Some((rel, obj)) = l.split_once('|') else {
            continue;
        };
        v.retain(|(r, _)| r != rel);
        v.push((rel.to_string(), obj.to_string()));
    }
    v
}

fn guardar(rel: &str, obj: &str) -> std::io::Result<()> {
    let Some(r) = ruta() else {
        return Err(std::io::Error::other("no hay carpeta de datos"));
    };
    if let Some(d) = r.parent() {
        fs::create_dir_all(d)?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(r)?;
    writeln!(f, "{rel}|{obj}")
}

/// Limpia un valor: sin signos de los costados y con la primera letra en mayúscula
/// si parece un nombre propio.
fn valor(x: &str) -> String {
    x.trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

fn capitalizar(x: &str) -> String {
    x.split(' ')
        .map(|p| {
            let mut c = p.chars();
            c.next().map_or(String::new(), |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Qué quiere decir la frase: un hecho nuevo o una pregunta sobre uno.
#[derive(Debug, PartialEq)]
pub enum Dicho {
    Nuevo(String, String),
    Pregunta(String),
    Todo,
}

/// Interpreta la frase; `texto` es la original (para conservar mayúsculas) y
/// `normal` la normalizada. Ambas tienen las mismas palabras.
pub fn interpretar(texto: &str, normal: &str) -> Option<Dicho> {
    let limpio = normal.replace(['¿', '?'], "");
    let normal = limpio.as_str();
    let palabras: Vec<&str> = texto.split_whitespace().collect();
    let np: Vec<&str> = normal.split_whitespace().collect();
    if palabras.len() != np.len() || np.len() < 2 {
        return None;
    }
    if matches!(
        normal.trim_end_matches('?').trim(),
        "que sabes de mi"
            | "que sabes sobre mi"
            | "que te conte"
            | "que te dije de mi"
            | "que recordas de mi"
    ) {
        return Some(Dicho::Todo);
    }
    if let Some(r) = pregunta_de(&np) {
        return Some(Dicho::Pregunta(r));
    }
    // «mi hermano se llama Juan», «mi perro es Rex»
    if np[0] == "mi" && np.len() >= 4 {
        let desde = if np[2..].starts_with(&["se", "llama"]) {
            4
        } else if np[2] == "es" {
            3
        } else {
            return None;
        };
        if np.len() <= desde || np.len() - desde > 3 {
            return None;
        }
        if matches!(
            np[desde],
            "un" | "una" | "el" | "la" | "muy" | "re" | "mas" | "bastante"
        ) {
            return None;
        }
        let obj = valor(&palabras[desde..].join(" "));
        if obj.is_empty() {
            return None;
        }
        return Some(Dicho::Nuevo(np[1].to_string(), capitalizar(&obj)));
    }
    let casos: [(&[&str], &str); 4] = [
        (&["vivo", "en"], "vivo en"),
        (&["trabajo", "en"], "trabajo en"),
        (&["trabajo", "de"], "trabajo de"),
        (&["estudio"], "estudio"),
    ];
    for (pref, rel) in casos {
        if np.starts_with(pref) && np.len() > pref.len() && np.len() <= pref.len() + 4 {
            let obj = valor(&palabras[pref.len()..].join(" "));
            return Some(Dicho::Nuevo(rel.to_string(), capitalizar(&obj)));
        }
    }
    if np.len() == 3 && np[0] == "tengo" && np[2] == "años" && np[1].parse::<u32>().is_ok() {
        return Some(Dicho::Nuevo("edad".into(), np[1].to_string()));
    }
    None
}

fn pregunta_de(np: &[&str]) -> Option<String> {
    let n = normalizar(&np.join(" "));
    let n = n.trim_end_matches('?').trim();
    for p in [
        "como se llama mi ",
        "quien es mi ",
        "cual es mi ",
        "que es mi ",
        "como es mi ",
    ] {
        if let Some(c) = n.strip_prefix(p) {
            return Some(c.trim().to_string());
        }
    }
    match n {
        "donde vivo" | "en donde vivo" | "sabes donde vivo" => Some("vivo en".into()),
        "donde trabajo" | "en donde trabajo" => Some("trabajo en".into()),
        "cuantos años tengo" | "que edad tengo" | "sabes cuantos años tengo" => {
            Some("edad".into())
        }
        "que estudio" => Some("estudio".into()),
        _ => None,
    }
}

fn frase(rel: &str, obj: &str) -> String {
    match rel {
        "vivo en" => format!("Vivís en {obj}."),
        "trabajo en" | "trabajo de" => format!("Trabajás {} {obj}.", &rel[8..]),
        "estudio" => format!("Estudiás {obj}."),
        "edad" => format!("Tenés {obj} años."),
        _ => format!("Tu {rel}: {obj}."),
    }
}

/// Responde a lo dicho; `None` si no es sobre hechos (para que siga el camino normal).
pub fn responder(texto: &str, normal: &str) -> Option<String> {
    match interpretar(texto, normal)? {
        Dicho::Nuevo(rel, obj) => match guardar(&rel, &obj) {
            Ok(()) => Some(format!("Anotado. {}", frase(&rel, &obj))),
            Err(e) => Some(format!("No pude guardarlo: {e}")),
        },
        Dicho::Pregunta(rel) => {
            let hechos = todos();
            match hechos.iter().find(|(r, _)| *r == rel) {
                Some((r, o)) => Some(frase(r, o)),
                None => Some(format!(
                    "No sé eso todavía. Contame, por ejemplo «mi {rel} se llama ...»."
                )),
            }
        }
        Dicho::Todo => {
            let mut hechos = todos();
            if let Some(n) = crate::charla::nombre() {
                hechos.insert(0, ("nombre".into(), n));
            }
            if hechos.is_empty() {
                return Some("Todavía no me contaste nada sobre vos.".into());
            }
            Some(format!(
                "Me contaste: {}.",
                hechos
                    .iter()
                    .map(|(r, o)| format!("{r}: {o}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn d(t: &str) -> Option<Dicho> {
        interpretar(t, &normalizar(t))
    }

    #[test]
    fn entiende_hechos_y_preguntas() {
        assert_eq!(
            d("mi hermano se llama Juan Pablo"),
            Some(Dicho::Nuevo("hermano".into(), "Juan Pablo".into()))
        );
        assert_eq!(
            d("mi perro es Rex"),
            Some(Dicho::Nuevo("perro".into(), "Rex".into()))
        );
        assert_eq!(
            d("vivo en Rosario"),
            Some(Dicho::Nuevo("vivo en".into(), "Rosario".into()))
        );
        assert_eq!(
            d("tengo 30 años"),
            Some(Dicho::Nuevo("edad".into(), "30".into()))
        );
        assert_eq!(
            d("¿cómo se llama mi hermano?"),
            Some(Dicho::Pregunta("hermano".into()))
        );
        assert_eq!(d("dónde vivo"), Some(Dicho::Pregunta("vivo en".into())));
        assert_eq!(d("que sabes de mi"), Some(Dicho::Todo));
    }

    #[test]
    fn no_se_confunde_con_otras_frases() {
        assert_eq!(d("mi pc es una porquería enorme y lenta"), None);
        assert_eq!(d("abrí mi carpeta"), None);
        assert_eq!(d("hola"), None);
        assert_eq!(d("mi compu es un desastre"), None);
    }

    #[test]
    fn el_ultimo_dicho_gana() {
        let v = leer("perro|Rex\nhermano|Juan\nperro|Toby\n");
        assert_eq!(v.iter().find(|(r, _)| r == "perro").unwrap().1, "Toby");
        assert_eq!(v.len(), 2);
    }
}
