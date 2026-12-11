use std::env;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::apps::App;
use crate::orden::Carpeta;

/// Máximo de memoria residente que llegó a usar el proceso.
pub fn ram_pico_kib() -> Option<u64> {
    let estado = fs::read_to_string("/proc/self/status").ok()?;
    let linea = estado.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    linea.split_whitespace().next()?.parse().ok()
}

/// Tiempo de CPU del hilo principal (el programa usa uno solo).
pub fn tiempo_cpu() -> Option<Duration> {
    let datos = fs::read_to_string("/proc/self/schedstat").ok()?;
    let nanos = datos.split_whitespace().next()?.parse().ok()?;
    Some(Duration::from_nanos(nanos))
}

fn personal() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// Respeta los nombres configurados (`Escritorio` o `Desktop`, etc.).
pub fn carpeta(cual: Carpeta) -> Option<PathBuf> {
    let casa = personal()?;
    let (clave, alternativas): (&str, &[&str]) = match cual {
        Carpeta::Personal => return Some(casa),
        Carpeta::Escritorio => ("XDG_DESKTOP_DIR", &["Escritorio", "Desktop"]),
        Carpeta::Descargas => ("XDG_DOWNLOAD_DIR", &["Descargas", "Downloads"]),
        Carpeta::Documentos => ("XDG_DOCUMENTS_DIR", &["Documentos", "Documents"]),
        Carpeta::Imagenes => ("XDG_PICTURES_DIR", &["Imágenes", "Pictures"]),
        Carpeta::Musica => ("XDG_MUSIC_DIR", &["Música", "Music"]),
        Carpeta::Videos => ("XDG_VIDEOS_DIR", &["Vídeos", "Videos"]),
    };
    let config = fs::read_to_string(casa.join(".config/user-dirs.dirs")).unwrap_or_default();
    let configurada = config.lines().find_map(|l| {
        let valor = l
            .trim()
            .strip_prefix(clave)?
            .strip_prefix('=')?
            .trim_matches('"');
        Some(match valor.strip_prefix("$HOME/") {
            Some(resto) => casa.join(resto),
            None => PathBuf::from(valor),
        })
    });
    configurada
        .into_iter()
        .chain(alternativas.iter().map(|a| casa.join(a)))
        .find(|r| r.is_dir())
}

/// Carpetas donde suelen estar los programas.
pub fn carpetas_programas() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from("/opt")];
    v.extend(personal().map(|c| c.join(".local/bin")));
    v
}

/// Dónde se guarda lo aprendido.
pub fn carpeta_datos() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|r| r.is_absolute())
        .or_else(|| Some(personal()?.join(".local/share")))
        .map(|r| r.join("velin-pal"))
}

/// Aplicaciones declaradas en archivos `.desktop`.
pub fn aplicaciones() -> Vec<App> {
    let mut carpetas = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
    ];
    if let Some(casa) = personal() {
        carpetas.push(casa.join(".local/share/applications"));
    }
    carpetas
        .iter()
        .filter_map(|c| fs::read_dir(c).ok())
        .flat_map(|e| e.flatten())
        .map(|e| e.path())
        .filter(|r| r.extension().is_some_and(|x| x == "desktop"))
        .flat_map(|r| leer_desktop(&r))
        .collect()
}

/// Devuelve una entrada por cada nombre (en inglés y en español).
fn leer_desktop(ruta: &Path) -> Vec<App> {
    let Ok(texto) = fs::read_to_string(ruta) else {
        return Vec::new();
    };
    let mut nombres = Vec::new();
    let mut comando = Vec::new();
    let mut en_seccion = false;
    for linea in texto.lines().map(str::trim) {
        if linea.starts_with('[') {
            en_seccion = linea == "[Desktop Entry]";
            continue;
        }
        let Some((clave, valor)) = linea.split_once('=') else {
            continue;
        };
        if !en_seccion {
            continue;
        }
        match clave.trim() {
            "Name" | "Name[es]" | "Name[es_AR]" => nombres.push(valor.trim().to_string()),
            "Exec" => comando = separar(valor.trim()),
            // Ocultas o de consola: no se ofrecen.
            "NoDisplay" | "Hidden" | "Terminal" if valor.trim() == "true" => return Vec::new(),
            _ => {}
        }
    }
    if comando.is_empty() {
        return Vec::new();
    }
    nombres
        .into_iter()
        .map(|nombre| App {
            nombre,
            ruta: ruta.to_path_buf(),
            comando: comando.clone(),
        })
        .collect()
}

/// Separa la línea `Exec` respetando comillas y descartando `%f`, `%U`, etc.
fn separar(exec: &str) -> Vec<String> {
    let mut partes = Vec::new();
    let mut actual = String::new();
    let mut comillas = false;
    let mut letras = exec.chars();
    while let Some(c) = letras.next() {
        match c {
            '"' => comillas = !comillas,
            '\\' if comillas => actual.extend(letras.next()),
            c if c.is_whitespace() && !comillas => {
                if !actual.is_empty() {
                    partes.push(std::mem::take(&mut actual));
                }
            }
            c => actual.push(c),
        }
    }
    if !actual.is_empty() {
        partes.push(actual);
    }
    partes.retain(|p| !(p.len() == 2 && p.starts_with('%')));
    partes
}

fn lanzar(programa: &str, argumentos: &[&std::ffi::OsStr]) -> io::Result<()> {
    Command::new(programa)
        .args(argumentos)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Grupo propio: un Ctrl+C en Velin Pal no cierra lo que abrió.
        .process_group(0)
        .spawn()
        .map(drop)
}

pub fn abrir_aplicacion(app: &App) -> io::Result<()> {
    let Some((programa, resto)) = app.comando.split_first() else {
        return Err(io::Error::other("la aplicación no dice cómo abrirse"));
    };
    let resto: Vec<&std::ffi::OsStr> = resto.iter().map(|a| a.as_ref()).collect();
    lanzar(programa, &resto)
}

pub fn abrir_carpeta(ruta: &Path) -> io::Result<()> {
    lanzar("xdg-open", &[ruta.as_os_str()])
}
