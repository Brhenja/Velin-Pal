//! Búsqueda por nombre, sin índice ni procesos en segundo plano.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::orden::{normalizar, Tipo};

const MAXIMO: usize = 20;
const PLAZO: Duration = Duration::from_secs(60);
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
fn es_ejecutable(_entrada: &fs::DirEntry, nombre: &str) -> bool {
    nombre.ends_with(".exe")
}

#[cfg(not(windows))]
fn es_ejecutable(entrada: &fs::DirEntry, _nombre: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    entrada
        .metadata()
        .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// Mira primero las carpetas `primero` y después el resto de `raiz`, por
/// niveles. Avisa cada hallazgo apenas aparece. No sigue enlaces.
pub fn buscar(
    primero: &[PathBuf],
    raiz: &Path,
    tipo: &Tipo,
    palabras: &[String],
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
    let resto = VecDeque::from([raiz.to_path_buf()]);

    for (mut pendientes, es_resto) in [(preferidas, false), (resto, true)] {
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
                let es_del_tipo = match tipo {
                    Tipo::Cualquiera => true,
                    Tipo::Carpeta => clase.is_dir(),
                    Tipo::Extension(e) => clase.is_file() && nombre.ends_with(&format!(".{e}")),
                    Tipo::Ejecutable => clase.is_file() && es_ejecutable(&entrada, &nombre),
                };
                // «geometry dash» también encuentra «GeometryDash.exe».
                let compacto = nombre.replace([' ', '-', '_'], "");
                // Las preferidas ya se recorrieron: no se repiten.
                let ya_vista = es_resto && clase.is_dir() && primero.contains(&entrada.path());
                if es_del_tipo
                    && palabras
                        .iter()
                        .all(|p| nombre.contains(p.as_str()) || compacto.contains(p.as_str()))
                {
                    r.encontrados += 1;
                    hallazgo(&entrada.path());
                }
                if clase.is_dir() && !ya_vista && !SALTEAR.contains(&nombre.as_str()) {
                    pendientes.push_back(entrada.path());
                }
            }
        }
    }
    r
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn encuentra_por_nombre_y_tipo() {
        let raiz = std::env::temp_dir().join(format!("velin-busqueda-{}", std::process::id()));
        fs::create_dir_all(raiz.join("Juegos/Velin")).unwrap();
        fs::write(raiz.join("Juegos/Mods 1.12.2.zip"), b"").unwrap();
        fs::write(raiz.join("Juegos/mods.txt"), b"").unwrap();

        let hallar = |tipo: Tipo, palabras: &[&str]| {
            let palabras: Vec<String> = palabras.iter().map(|p| p.to_string()).collect();
            let mut rutas = Vec::new();
            // «Juegos» como preferida no debe aparecer dos veces.
            let primero = [raiz.join("Juegos")];
            buscar(&primero, &raiz, &tipo, &palabras, |r| {
                rutas.push(r.to_path_buf())
            });
            rutas
        };

        let zip = hallar(Tipo::Extension("zip"), &["mods", "1.12.2"]);
        assert_eq!(zip, [raiz.join("Juegos").join("Mods 1.12.2.zip")]);
        let carpeta = hallar(Tipo::Carpeta, &["velin"]);
        assert_eq!(carpeta, [raiz.join("Juegos").join("Velin")]);
        assert_eq!(hallar(Tipo::Carpeta, &["juegos"]), [raiz.join("Juegos")]);
        fs::remove_dir_all(raiz).unwrap();
    }
}
