//! Ordenar una carpeta: vista previa, movimiento sin pisar nada y deshacer.
//!
//! Reglas: solo archivos sueltos de la carpeta (nada de subcarpetas, enlaces ni
//! ocultos), nunca se borra ni se sobrescribe, y cada movimiento se anota en el
//! historial *antes* de hacerse, para poder deshacerlo aunque algo se corte.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::plataforma;

/// Subcarpeta donde queda todo lo ordenado.
pub const DESTINO: &str = "Ordenado";
const MAX_ARCHIVOS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movimiento {
    pub desde: PathBuf,
    pub hacia: PathBuf,
    /// Vacía en los movimientos leídos del historial.
    pub categoria: &'static str,
}

pub struct Plan {
    pub movimientos: Vec<Movimiento>,
    /// Archivos que no se tocan porque ya hay otro con ese nombre en el destino.
    pub saltados: usize,
    pub truncado: bool,
}

pub struct Lote {
    pub id: u64,
    pub carpeta: PathBuf,
    pub movimientos: Vec<Movimiento>,
}

#[derive(Default)]
pub struct Informe {
    pub hechos: usize,
    pub problemas: Vec<String>,
}

/// `None`: no se toca (accesos directos, programas, archivos del sistema, cosas
/// a medio descargar, archivos sin extensión).
pub fn categoria(nombre: &str) -> Option<&'static str> {
    let minuscula = nombre.to_lowercase();
    if minuscula.starts_with('.')
        || minuscula.starts_with("~$")
        || matches!(minuscula.as_str(), "desktop.ini" | "thumbs.db")
    {
        return None;
    }
    let (_, extension) = minuscula.rsplit_once('.')?;
    Some(match extension {
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "xls" | "xlsx" | "ods" | "csv"
        | "ppt" | "pptx" | "odp" | "epub" => "Documentos",
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff"
        | "heic" => "Imagenes",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "opus" => "Musica",
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "mpg" | "mpeg" => "Videos",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" => "Comprimidos",
        "exe" | "msi" | "lnk" | "url" | "desktop" | "ini" | "sys" | "dll" | "bat" | "cmd"
        | "ps1" | "sh" | "jar" | "tmp" | "part" | "crdownload" | "download" | "lock" => {
            return None
        }
        _ => "Otros",
    })
}

pub fn planificar(carpeta: &Path) -> io::Result<Plan> {
    match carpeta.to_str() {
        Some(t) if !t.contains(['|', '\n']) => {}
        _ => {
            return Err(io::Error::other(
                "la ruta tiene un carácter que no puedo registrar",
            ))
        }
    }
    let mut movimientos = Vec::new();
    let mut saltados = 0;
    let mut truncado = false;
    for entrada in fs::read_dir(carpeta)?.flatten() {
        // `file_type` no sigue enlaces: un acceso directo o enlace no es «archivo».
        if !entrada.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let Ok(nombre) = entrada.file_name().into_string() else {
            saltados += 1;
            continue;
        };
        let Some(categoria) = categoria(&nombre) else {
            continue;
        };
        let hacia = carpeta.join(DESTINO).join(categoria).join(&nombre);
        if nombre.contains(['|', '\n']) || hacia.symlink_metadata().is_ok() {
            saltados += 1;
            continue;
        }
        if movimientos.len() == MAX_ARCHIVOS {
            truncado = true;
            break;
        }
        movimientos.push(Movimiento {
            desde: entrada.path(),
            hacia,
            categoria,
        });
    }
    movimientos.sort_by(|a, b| (a.categoria, &a.desde).cmp(&(b.categoria, &b.desde)));
    Ok(Plan {
        movimientos,
        saltados,
        truncado,
    })
}

pub fn ejecutar(historial: &Path, carpeta: &Path, plan: &Plan, id: u64) -> io::Result<Informe> {
    if let Some(padre) = historial.parent() {
        fs::create_dir_all(padre)?;
    }
    let mut diario = OpenOptions::new()
        .create(true)
        .append(true)
        .open(historial)?;
    writeln!(diario, "lote|{id}|{}", carpeta.display())?;
    let mut informe = Informe::default();
    for m in &plan.movimientos {
        // Primero se anota y después se mueve.
        writeln!(
            diario,
            "mover|{id}|{}|{}",
            m.desde.display(),
            m.hacia.display()
        )?;
        diario.flush()?;
        let nombre = m.desde.file_name().unwrap_or_default().to_string_lossy();
        if let Some(padre) = m.hacia.parent() {
            if let Err(e) = fs::create_dir_all(padre) {
                informe.problemas.push(format!("{nombre}: {e}"));
                continue;
            }
        }
        match plataforma::mover_sin_pisar(&m.desde, &m.hacia) {
            Ok(()) if m.hacia.is_file() && m.desde.symlink_metadata().is_err() => {
                informe.hechos += 1;
            }
            Ok(()) => informe
                .problemas
                .push(format!("{nombre}: no pude comprobar el movimiento")),
            Err(e) => informe.problemas.push(format!("{nombre}: {e}")),
        }
    }
    Ok(informe)
}

/// Un número de lote que no se repite, aunque se ordene dos veces en el mismo milisegundo.
pub fn siguiente_id(historial: &Path, ahora_ms: u64) -> u64 {
    let mayor = fs::read_to_string(historial)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            l.strip_prefix("lote|")?
                .split('|')
                .next()?
                .parse::<u64>()
                .ok()
        })
        .max();
    mayor.map_or(ahora_ms, |m| ahora_ms.max(m + 1))
}

/// El último ordenamiento que todavía no se deshizo.
pub fn ultimo_lote(historial: &Path, carpeta: Option<&Path>) -> Option<Lote> {
    let texto = fs::read_to_string(historial).ok()?;
    let mut lotes: Vec<Lote> = Vec::new();
    let mut cerrados: Vec<u64> = Vec::new();
    for linea in texto.lines() {
        let mut partes = linea.splitn(4, '|');
        match (partes.next(), partes.next(), partes.next(), partes.next()) {
            (Some("lote"), Some(id), Some(c), None) => {
                if let Ok(id) = id.parse() {
                    lotes.push(Lote {
                        id,
                        carpeta: PathBuf::from(c),
                        movimientos: Vec::new(),
                    });
                }
            }
            (Some("mover"), Some(id), Some(d), Some(h)) => {
                if let (Ok(id), Some(lote)) = (id.parse::<u64>(), lotes.last_mut()) {
                    if lote.id == id {
                        lote.movimientos.push(Movimiento {
                            desde: d.into(),
                            hacia: h.into(),
                            categoria: "",
                        });
                    }
                }
            }
            (Some("deshecho"), Some(id), ..) => {
                if let Ok(id) = id.parse() {
                    cerrados.push(id);
                }
            }
            _ => {}
        }
    }
    lotes
        .into_iter()
        .rev()
        .find(|l| !cerrados.contains(&l.id) && carpeta.is_none_or(|c| l.carpeta == c))
}

fn por_devolver(m: &Movimiento, carpeta: &Path) -> bool {
    // El historial es un archivo de texto: no se confía en él para salir de la carpeta.
    m.desde.starts_with(carpeta)
        && m.hacia.starts_with(carpeta)
        && m.hacia.is_file()
        && m.desde.symlink_metadata().is_err()
}

/// Cuántos archivos siguen donde se dejaron y se pueden devolver.
pub fn pendientes(lote: &Lote) -> usize {
    lote.movimientos
        .iter()
        .filter(|m| por_devolver(m, &lote.carpeta))
        .count()
}

/// Marca el lote como deshecho sin mover nada.
pub fn cerrar(historial: &Path, lote: &Lote) -> io::Result<()> {
    let mut f = OpenOptions::new().append(true).open(historial)?;
    writeln!(f, "deshecho|{}", lote.id)
}

pub fn deshacer(historial: &Path, lote: &Lote) -> Informe {
    let mut informe = Informe::default();
    for m in lote.movimientos.iter().rev() {
        if !m.hacia.is_file() {
            continue; // Nunca se movió (falló o se cortó).
        }
        let nombre = m.hacia.file_name().unwrap_or_default().to_string_lossy();
        if !m.desde.starts_with(&lote.carpeta) || !m.hacia.starts_with(&lote.carpeta) {
            informe
                .problemas
                .push(format!("{nombre}: la ruta no está en la carpeta ordenada"));
        } else if m.desde.symlink_metadata().is_ok() {
            informe.problemas.push(format!(
                "{nombre}: ya hay otro archivo en su lugar original"
            ));
        } else {
            match plataforma::mover_sin_pisar(&m.hacia, &m.desde) {
                Ok(()) => informe.hechos += 1,
                Err(e) => informe.problemas.push(format!("{nombre}: {e}")),
            }
        }
    }
    if informe.problemas.is_empty() {
        if let Err(e) = cerrar(historial, lote) {
            informe
                .problemas
                .push(format!("no pude anotar el deshacer: {e}"));
        }
        // Solo desaparecen las carpetas vacías que creó el ordenamiento.
        for m in &lote.movimientos {
            if let Some(categoria) = m.hacia.parent() {
                let _ = fs::remove_dir(categoria);
                if let Some(destino) = categoria.parent() {
                    let _ = fs::remove_dir(destino);
                }
            }
        }
    }
    informe
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn carpeta_temp(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("velin-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn clasifica_y_respeta_lo_delicado() {
        assert_eq!(categoria("Tarea.PDF"), Some("Documentos"));
        assert_eq!(categoria("foto.jpeg"), Some("Imagenes"));
        assert_eq!(categoria("mods 1.12.2.zip"), Some("Comprimidos"));
        assert_eq!(categoria("algo.xyz"), Some("Otros"));
        for intocable in [
            "Paint.lnk",
            "setup.exe",
            "desktop.ini",
            ".bashrc",
            "README",
            "a.crdownload",
            "~$tarea.docx",
        ] {
            assert_eq!(categoria(intocable), None, "{intocable}");
        }
    }

    #[test]
    fn ordena_y_deshace_sin_perder_nada() {
        let d = carpeta_temp("ordena");
        let h = carpeta_temp("ordena-h").join("historial.txt");
        for f in [
            "a.pdf",
            "b.JPG",
            "c.exe",
            "d.zip",
            "sin_extension",
            ".oculto.txt",
        ] {
            fs::write(d.join(f), f).unwrap();
        }
        fs::create_dir(d.join("Sub")).unwrap();

        let plan = planificar(&d).unwrap();
        assert_eq!(plan.movimientos.len(), 3);
        let informe = ejecutar(&h, &d, &plan, 1).unwrap();
        assert_eq!((informe.hechos, informe.problemas.len()), (3, 0));
        assert_eq!(
            fs::read_to_string(d.join("Ordenado/Documentos/a.pdf")).unwrap(),
            "a.pdf"
        );
        assert!(d.join("c.exe").is_file() && d.join("Sub").is_dir());
        assert!(!d.join("a.pdf").exists());

        let lote = ultimo_lote(&h, Some(&d)).unwrap();
        assert_eq!(pendientes(&lote), 3);
        let informe = deshacer(&h, &lote);
        assert_eq!((informe.hechos, informe.problemas.len()), (3, 0));
        assert_eq!(fs::read_to_string(d.join("a.pdf")).unwrap(), "a.pdf");
        assert!(!d.join(DESTINO).exists());
        assert!(ultimo_lote(&h, None).is_none());
    }

    #[test]
    fn nunca_pisa_un_archivo_existente() {
        let d = carpeta_temp("pisar");
        let h = carpeta_temp("pisar-h").join("historial.txt");
        fs::write(d.join("a.pdf"), "nuevo").unwrap();
        let plan = planificar(&d).unwrap();
        // Aparece otro archivo con ese nombre justo después de la vista previa.
        fs::create_dir_all(d.join("Ordenado/Documentos")).unwrap();
        fs::write(d.join("Ordenado/Documentos/a.pdf"), "viejo").unwrap();

        let informe = ejecutar(&h, &d, &plan, 2).unwrap();
        assert_eq!((informe.hechos, informe.problemas.len()), (0, 1));
        assert_eq!(fs::read_to_string(d.join("a.pdf")).unwrap(), "nuevo");
        assert_eq!(
            fs::read_to_string(d.join("Ordenado/Documentos/a.pdf")).unwrap(),
            "viejo"
        );
    }

    #[test]
    fn la_vista_previa_salta_lo_que_ya_existe() {
        let d = carpeta_temp("salta");
        fs::write(d.join("a.pdf"), "").unwrap();
        fs::create_dir_all(d.join("Ordenado/Documentos")).unwrap();
        fs::write(d.join("Ordenado/Documentos/a.pdf"), "").unwrap();
        let plan = planificar(&d).unwrap();
        assert_eq!((plan.movimientos.len(), plan.saltados), (0, 1));
    }

    #[test]
    fn no_devuelve_sobre_otro_archivo() {
        let d = carpeta_temp("devuelve");
        let h = carpeta_temp("devuelve-h").join("historial.txt");
        fs::write(d.join("a.pdf"), "original").unwrap();
        let plan = planificar(&d).unwrap();
        ejecutar(&h, &d, &plan, 3).unwrap();
        fs::write(d.join("a.pdf"), "otro").unwrap(); // Alguien creó uno nuevo.
        let lote = ultimo_lote(&h, None).unwrap();
        let informe = deshacer(&h, &lote);
        assert_eq!((informe.hechos, informe.problemas.len()), (0, 1));
        assert_eq!(fs::read_to_string(d.join("a.pdf")).unwrap(), "otro");
        assert_eq!(
            fs::read_to_string(d.join("Ordenado/Documentos/a.pdf")).unwrap(),
            "original"
        );
    }
}
