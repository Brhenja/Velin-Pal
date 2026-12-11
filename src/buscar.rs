//! Búsqueda por nombre, sin índice ni procesos en segundo plano.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::orden::{normalizar, Tipo};

const MAXIMO: usize = 20;
const PLAZO: Duration = Duration::from_secs(10);
/// Carpetas enormes que casi nunca interesan.
const SALTEAR: &[&str] = &["appdata", "node_modules", "target", "$recycle.bin"];

pub struct Resultado {
    pub rutas: Vec<PathBuf>,
    /// Se cortó por cantidad o por tiempo.
    pub incompleto: bool,
}

/// Recorre por niveles: lo menos escondido aparece primero. No sigue enlaces.
pub fn buscar(raiz: &Path, tipo: &Tipo, palabras: &[String]) -> Resultado {
    let inicio = Instant::now();
    let mut pendientes = VecDeque::from([raiz.to_path_buf()]);
    let mut rutas = Vec::new();

    while let Some(carpeta) = pendientes.pop_front() {
        let Ok(entradas) = fs::read_dir(&carpeta) else {
            continue; // Sin permiso: se sigue con las demás.
        };
        for entrada in entradas.flatten() {
            if rutas.len() == MAXIMO || inicio.elapsed() > PLAZO {
                return Resultado {
                    rutas,
                    incompleto: true,
                };
            }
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
            };
            if es_del_tipo && palabras.iter().all(|p| nombre.contains(p.as_str())) {
                rutas.push(entrada.path());
            }
            if clase.is_dir() && !SALTEAR.contains(&nombre.as_str()) {
                pendientes.push_back(entrada.path());
            }
        }
    }
    Resultado {
        rutas,
        incompleto: false,
    }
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

        let zip = buscar(
            &raiz,
            &Tipo::Extension("zip"),
            &["mods".into(), "1.12.2".into()],
        );
        assert_eq!(zip.rutas, [raiz.join("Juegos").join("Mods 1.12.2.zip")]);
        let carpeta = buscar(&raiz, &Tipo::Carpeta, &["velin".into()]);
        assert_eq!(carpeta.rutas, [raiz.join("Juegos").join("Velin")]);
        fs::remove_dir_all(raiz).unwrap();
    }
}
