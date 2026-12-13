//! Elige qué aplicación instalada corresponde a un nombre.

use std::path::PathBuf;

use std::fs::{self, OpenOptions};
use std::io::{self, Write};

use crate::orden::normalizar;
use crate::plataforma;

#[derive(Debug, Clone)]
pub struct App {
    pub nombre: String,
    /// Acceso directo o ejecutable (se usa en Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub ruta: PathBuf,
    /// Solo Linux: programa y argumentos ya separados (nunca pasa por un shell).
    #[cfg_attr(windows, allow(dead_code))]
    pub comando: Vec<String>,
}

/// Los programas que vos confirmaste, primero (ganan ante un empate).
pub fn conocidas() -> Vec<App> {
    let mut todas = guardadas();
    todas.extend(plataforma::aplicaciones());
    todas
}

fn archivo_guardadas() -> Option<PathBuf> {
    plataforma::carpeta_datos().map(|c| c.join("apps.txt"))
}

fn guardadas() -> Vec<App> {
    let Some(texto) = archivo_guardadas().and_then(|r| fs::read_to_string(r).ok()) else {
        return Vec::new();
    };
    texto
        .lines()
        .rev() // La más reciente primero.
        .filter_map(|linea| {
            let (nombre, ruta) = linea.split_once('|')?;
            let ruta = PathBuf::from(ruta);
            ruta.is_file().then(|| App {
                nombre: nombre.to_string(),
                comando: vec![ruta.to_string_lossy().into_owned()],
                ruta,
            })
        })
        .collect()
}

/// Recuerda que `nombre` abre `ruta`. Solo agrega al final del archivo.
pub fn guardar(nombre: &str, ruta: &std::path::Path) -> io::Result<()> {
    let ruta_texto = ruta.to_string_lossy();
    if nombre.contains(['|', '\n']) || ruta_texto.contains(['|', '\n']) {
        return Err(io::Error::other(
            "el nombre o la ruta tienen un carácter no permitido",
        ));
    }
    let archivo = archivo_guardadas().ok_or_else(|| io::Error::other("no sé dónde guardar"))?;
    if let Some(carpeta) = archivo.parent() {
        fs::create_dir_all(carpeta)?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(archivo)?;
    writeln!(f, "{}|{ruta_texto}", nombre.trim())
}

pub fn es_desinstalador(nombre: &str) -> bool {
    let n = normalizar(nombre);
    n.contains("uninstall") || n.contains("desinstal")
}

/// Nombres genéricos y las aplicaciones que pueden cumplirlos, por preferencia.
const ALIAS: &[(&str, &[&str])] = &[
    (
        "navegador",
        &[
            "thorium",
            "firefox",
            "google chrome",
            "chromium",
            "microsoft edge",
        ],
    ),
    (
        "internet",
        &[
            "thorium",
            "firefox",
            "google chrome",
            "chromium",
            "microsoft edge",
        ],
    ),
    (
        "editor de texto",
        &["bloc de notas", "leafpad", "geany", "mousepad"],
    ),
    ("terminal", &["powershell", "roxterm", "xterm"]),
];

/// Lo que alguien quiere hacer y con qué se hace.
const PARA: &[(&str, &str)] = &[
    ("dibujar", "paint"),
    ("navegar", "navegador"),
    ("calcular", "calculadora"),
    ("anotar", "bloc de notas"),
    ("escribir", "bloc de notas"),
    ("tomar notas", "bloc de notas"),
    ("dibujo", "paint"),
];

/// Coincidencias del mejor nivel encontrado. Vacío si no hay ninguna.
pub fn elegir<'a>(apps: &'a [App], pedido: &str) -> Vec<&'a App> {
    let pedido = normalizar(pedido);
    if let Some((_, opciones)) = ALIAS.iter().find(|a| a.0 == pedido) {
        for opcion in *opciones {
            if let Some(app) = coincidencias(apps, opcion).first() {
                return vec![app];
            }
        }
    }
    coincidencias(apps, &pedido)
}

fn coincidencias<'a>(apps: &'a [App], pedido: &str) -> Vec<&'a App> {
    let mut mejor = u8::MAX;
    let mut lista: Vec<&App> = Vec::new();
    for app in apps {
        let nombre = normalizar(&app.nombre);
        // Nunca ofrecer desinstaladores.
        if es_desinstalador(&app.nombre) {
            continue;
        }
        let nivel = if nombre == pedido {
            0
        } else if nombre.starts_with(pedido) {
            1
        } else if pedido
            .split_whitespace()
            .all(|p| nombre.split_whitespace().any(|n| n.starts_with(p)))
        {
            2
        } else {
            continue;
        };
        if nivel < mejor {
            mejor = nivel;
            lista.clear();
        }
        if nivel == mejor && !lista.iter().any(|a| normalizar(&a.nombre) == nombre) {
            lista.push(app);
        }
    }
    lista
}

/// Busca el nombre de una aplicación instalada dentro de una frase suelta.
pub fn mencionada(apps: &[App], frase: &str) -> Option<String> {
    let frase = normalizar(frase);
    let palabras: Vec<&str> = frase
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let frase = format!(" {} ", palabras.join(" "));
    if let Some((alias, _)) = ALIAS.iter().find(|a| frase.contains(&format!(" {} ", a.0))) {
        return Some(alias.to_string());
    }
    if let Some((_, app)) = PARA.iter().find(|a| frase.contains(&format!(" {} ", a.0))) {
        return Some(app.to_string());
    }
    apps.iter()
        .map(|a| normalizar(&a.nombre))
        .filter(|n| frase.contains(&format!(" {n} ")))
        .max_by_key(String::len)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn lista(nombres: &[&str]) -> Vec<App> {
        nombres
            .iter()
            .map(|n| App {
                nombre: n.to_string(),
                ruta: PathBuf::new(),
                comando: Vec::new(),
            })
            .collect()
    }

    fn nombres(v: Vec<&App>) -> Vec<&str> {
        v.iter().map(|a| a.nombre.as_str()).collect()
    }

    #[test]
    fn elige_la_mejor_y_evita_desinstaladores() {
        let apps = lista(&[
            "Uninstall Velin Launcher",
            "Velin Launcher",
            "Thorium",
            "Paint",
        ]);
        assert_eq!(nombres(elegir(&apps, "velin launcher")), ["Velin Launcher"]);
        assert_eq!(nombres(elegir(&apps, "velin")), ["Velin Launcher"]);
        assert_eq!(nombres(elegir(&apps, "navegador")), ["Thorium"]);
        assert!(elegir(&apps, "photoshop").is_empty());
        assert_eq!(
            mencionada(&apps, "quiero dibujar algo"),
            Some("paint".into())
        );
        assert_eq!(
            mencionada(&apps, "quiero usar el paint ya"),
            Some("paint".into())
        );
    }

    #[test]
    fn actividades_sin_nombre_de_programa() {
        let apps = lista(&["Bloc de notas", "Paint"]);
        assert_eq!(
            mencionada(&apps, "quiero escribir").as_deref(),
            Some("bloc de notas")
        );
        assert_eq!(mencionada(&apps, "mejor dibujar").as_deref(), Some("paint"));
    }
}
