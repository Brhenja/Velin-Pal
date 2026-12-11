//! Búsqueda por nombre. Sin procesos en segundo plano: el índice (opcional) es
//! un archivo de texto que se arma solo cuando se lo pedís.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::orden::{normalizar, Tipo};

pub const MAXIMO: usize = 20;
const PLAZO: Duration = Duration::from_secs(60);
const PLAZO_INDICE: Duration = Duration::from_secs(300);
const MAXIMO_INDICE: usize = 3_000_000;
/// Carpetas enormes que casi nunca interesan.
const SALTEAR: &[&str] = &["appdata", "node_modules", "target", "$recycle.bin"];

pub struct Resultado {
    pub encontrados: usize,
    /// Cuántos archivos y carpetas llegó a mirar.
    pub mirados: usize,
    /// Se cortó por cantidad o por tiempo.
    pub incompleto: bool,
}

#[cfg(windows)]
fn es_ejecutable(_ruta: &Path, nombre: &str) -> bool {
    nombre.ends_with(".exe")
}

#[cfg(not(windows))]
fn es_ejecutable(ruta: &Path, _nombre: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(ruta).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// «geometry dash» también encuentra «GeometryDash.exe».
fn palabras_ok(nombre: &str, palabras: &[String]) -> bool {
    let compacto = nombre.replace([' ', '-', '_'], "");
    palabras
        .iter()
        .all(|p| nombre.contains(p.as_str()) || compacto.contains(p.as_str()))
}

fn tipo_ok(tipo: &Tipo, es_carpeta: bool, es_archivo: bool, nombre: &str, ruta: &Path) -> bool {
    match tipo {
        Tipo::Cualquiera => true,
        Tipo::Carpeta => es_carpeta,
        Tipo::Extension(e) => es_archivo && nombre.ends_with(&format!(".{e}")),
        Tipo::Ejecutable => es_archivo && es_ejecutable(ruta, nombre),
    }
}

/// Mira primero las carpetas de `primero` y, si `resto`, el resto de `raiz`, por
/// niveles. Avisa cada hallazgo apenas aparece. No sigue enlaces.
pub fn buscar(
    primero: &[PathBuf],
    raiz: &Path,
    tipo: &Tipo,
    palabras: &[String],
    resto: bool,
    mut hallazgo: impl FnMut(&Path),
) -> Resultado {
    let inicio = Instant::now();
    let mut r = Resultado {
        encontrados: 0,
        mirados: 0,
        incompleto: false,
    };
    // Una cola para las preferidas y otra para todo lo demás.
    let preferidas: VecDeque<PathBuf> = primero.iter().cloned().collect();
    let mut fases = vec![(preferidas, false)];
    if resto {
        fases.push((VecDeque::from([raiz.to_path_buf()]), true));
    }

    for (mut pendientes, es_resto) in fases {
        while let Some(carpeta) = pendientes.pop_front() {
            let Ok(entradas) = fs::read_dir(&carpeta) else {
                continue; // Sin permiso: se sigue con las demás.
            };
            for entrada in entradas.flatten() {
                if r.encontrados == MAXIMO || inicio.elapsed() > PLAZO {
                    r.incompleto = true;
                    return r;
                }
                r.mirados += 1;
                let Ok(clase) = entrada.file_type() else {
                    continue;
                };
                let nombre = normalizar(&entrada.file_name().to_string_lossy());
                if nombre.starts_with('.') || clase.is_symlink() {
                    continue;
                }
                let ruta = entrada.path();
                if palabras_ok(&nombre, palabras)
                    && tipo_ok(tipo, clase.is_dir(), clase.is_file(), &nombre, &ruta)
                {
                    r.encontrados += 1;
                    hallazgo(&ruta);
                }
                // Las preferidas ya se recorrieron: no se repiten.
                let ya_vista = es_resto && clase.is_dir() && primero.contains(&ruta);
                if clase.is_dir() && !ya_vista && !SALTEAR.contains(&nombre.as_str()) {
                    pendientes.push_back(ruta);
                }
            }
        }
    }
    r
}

/// Lista todo lo que hay bajo `raiz` en un archivo de texto (`d|ruta` o
/// `f|ruta`), para que las búsquedas no recorran el disco. Lo avisado en
/// `progreso` es la cantidad de elementos hasta el momento.
pub fn crear_indice(
    raiz: &Path,
    destino: &Path,
    mut progreso: impl FnMut(usize),
) -> io::Result<usize> {
    if let Some(carpeta) = destino.parent() {
        fs::create_dir_all(carpeta)?;
    }
    let temporal = destino.with_extension("tmp");
    let mut salida = BufWriter::new(File::create(&temporal)?);
    let inicio = Instant::now();
    let mut cantidad = 0usize;
    let mut pendientes = VecDeque::from([raiz.to_path_buf()]);

    'todo: while let Some(carpeta) = pendientes.pop_front() {
        let Ok(entradas) = fs::read_dir(&carpeta) else {
            continue;
        };
        for entrada in entradas.flatten() {
            if cantidad >= MAXIMO_INDICE || inicio.elapsed() > PLAZO_INDICE {
                break 'todo;
            }
            let Ok(clase) = entrada.file_type() else {
                continue;
            };
            let nombre = normalizar(&entrada.file_name().to_string_lossy());
            if nombre.starts_with('.') || clase.is_symlink() {
                continue;
            }
            let ruta = entrada.path();
            let texto = ruta.to_string_lossy();
            if texto.contains('\n') {
                continue;
            }
            writeln!(salida, "{}|{texto}", if clase.is_dir() { 'd' } else { 'f' })?;
            cantidad += 1;
            if cantidad.is_multiple_of(50_000) {
                progreso(cantidad);
            }
            if clase.is_dir() && !SALTEAR.contains(&nombre.as_str()) {
                pendientes.push_back(ruta);
            }
        }
    }
    salida.flush()?;
    drop(salida);
    fs::rename(&temporal, destino)?;
    Ok(cantidad)
}

/// Hace cuánto se armó el índice.
pub fn antiguedad(indice: &Path) -> Option<Duration> {
    let modificado = fs::metadata(indice).ok()?.modified().ok()?;
    SystemTime::now().duration_since(modificado).ok()
}

/// Busca en el índice, salteando lo que está dentro de `excluir` (ya se miró en
/// vivo). Comprueba que lo encontrado siga existiendo.
pub fn buscar_en_indice(
    indice: &Path,
    excluir: &[PathBuf],
    tipo: &Tipo,
    palabras: &[String],
    limite: usize,
    mut hallazgo: impl FnMut(&Path),
) -> io::Result<Resultado> {
    let mut r = Resultado {
        encontrados: 0,
        mirados: 0,
        incompleto: false,
    };
    for linea in BufReader::new(File::open(indice)?).lines() {
        let Ok(linea) = linea else {
            continue;
        };
        let Some((clase, ruta)) = linea.split_once('|') else {
            continue;
        };
        r.mirados += 1;
        let ruta = Path::new(ruta);
        let Some(nombre) = ruta.file_name().map(|n| normalizar(&n.to_string_lossy())) else {
            continue;
        };
        if !palabras_ok(&nombre, palabras)
            || !tipo_ok(tipo, clase == "d", clase == "f", &nombre, ruta)
            || excluir.iter().any(|e| ruta.starts_with(e))
            || ruta.symlink_metadata().is_err()
        {
            continue;
        }
        if r.encontrados == limite {
            r.incompleto = true;
            break;
        }
        r.encontrados += 1;
        hallazgo(ruta);
    }
    Ok(r)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn arbol(nombre: &str) -> PathBuf {
        let raiz = std::env::temp_dir().join(format!("velin-{nombre}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raiz);
        fs::create_dir_all(raiz.join("Juegos/Velin")).unwrap();
        fs::write(raiz.join("Juegos/Mods 1.12.2.zip"), b"").unwrap();
        fs::write(raiz.join("Juegos/mods.txt"), b"").unwrap();
        fs::create_dir_all(raiz.join("Otros")).unwrap();
        fs::write(raiz.join("Otros/mods viejos.zip"), b"").unwrap();
        raiz
    }

    fn palabras(p: &[&str]) -> Vec<String> {
        p.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn encuentra_por_nombre_y_tipo() {
        let raiz = arbol("busqueda");
        let hallar = |tipo: Tipo, p: &[&str]| {
            let mut rutas = Vec::new();
            // «Juegos» como preferida no debe aparecer dos veces.
            let primero = [raiz.join("Juegos")];
            buscar(&primero, &raiz, &tipo, &palabras(p), true, |r| {
                rutas.push(r.to_path_buf())
            });
            rutas
        };
        assert_eq!(
            hallar(Tipo::Extension("zip"), &["mods", "1.12.2"]),
            [raiz.join("Juegos").join("Mods 1.12.2.zip")]
        );
        assert_eq!(
            hallar(Tipo::Carpeta, &["velin"]),
            [raiz.join("Juegos").join("Velin")]
        );
        assert_eq!(hallar(Tipo::Carpeta, &["juegos"]), [raiz.join("Juegos")]);
        assert_eq!(hallar(Tipo::Extension("zip"), &["mods"]).len(), 2);
        fs::remove_dir_all(raiz).unwrap();
    }

    #[test]
    fn el_indice_encuentra_lo_mismo() {
        let raiz = arbol("indice");
        let indice = raiz
            .parent()
            .unwrap()
            .join(format!("velin-indice-{}.txt", std::process::id()));
        let n = crear_indice(&raiz, &indice, |_| {}).unwrap();
        assert!(n >= 6, "{n}");
        assert!(antiguedad(&indice).unwrap() < Duration::from_secs(60));

        let mut rutas = Vec::new();
        let excluir = [raiz.join("Juegos")];
        let r = buscar_en_indice(
            &indice,
            &excluir,
            &Tipo::Extension("zip"),
            &palabras(&["mods"]),
            20,
            |r| rutas.push(r.to_path_buf()),
        )
        .unwrap();
        // El de «Juegos» se excluyó (se miró en vivo); queda el otro.
        assert_eq!(
            (r.encontrados, rutas),
            (1, vec![raiz.join("Otros/mods viejos.zip")])
        );

        // Si el archivo ya no existe, no se ofrece.
        fs::remove_file(raiz.join("Otros/mods viejos.zip")).unwrap();
        let r = buscar_en_indice(
            &indice,
            &[],
            &Tipo::Extension("zip"),
            &palabras(&["viejos"]),
            20,
            |_| {},
        )
        .unwrap();
        assert_eq!(r.encontrados, 0);
        fs::remove_dir_all(&raiz).unwrap();
        fs::remove_file(indice).unwrap();
    }
}
