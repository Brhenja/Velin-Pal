//! Copiar, mover y renombrar (siempre con confirmación y sin pisar nada), ver lo último
//! que se descargó y encontrar los archivos que más pesan.

use crate::acciones::{self, Destino};
use crate::orden::{normalizar, Carpeta};
use crate::{es_programa, hace, plataforma, Pal};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Archivos {
    Copiar {
        origen: Option<String>,
        destino: Option<String>,
    },
    Mover {
        origen: Option<String>,
        destino: Option<String>,
    },
    Renombrar {
        origen: Option<String>,
        nuevo: Option<String>,
    },
    Recientes {
        descargas: bool,
        carpeta: Option<String>,
        abrir: bool,
    },
    Grandes {
        carpeta: Option<String>,
        minimo: u64,
    },
}

const RELLENO_OBJETO: &[&str] = &[
    "el", "la", "los", "las", "archivo", "carpeta", "mi", "me", "un", "una", "este", "esta",
];
const RELLENO_DESTINO: &[&str] = &[
    "el",
    "la",
    "los",
    "las",
    "carpeta",
    "mi",
    "de",
    "del",
    "directorio",
    "a",
    "al",
];
const ESO: &[&str] = &["eso", "esa", "ese", "lo", "la", "esto"];

fn unir(o: &[&str], n: &[&str], relleno: &[&str]) -> Option<String> {
    let ini = n.iter().position(|w| !relleno.contains(w))?;
    let t = o[ini..].join(" ");
    let t = t
        .trim_matches(|c: char| c == '"' || c == '\'' || c == ',')
        .to_string();
    (!t.is_empty()).then_some(t)
}

fn bytes_de(n: f64, unidad: &str) -> Option<u64> {
    let f = match unidad {
        "kb" | "k" => 1e3,
        "mb" | "m" | "mega" | "megas" => 1e6,
        "gb" | "g" | "giga" | "gigas" => 1e9,
        _ => return None,
    };
    Some((n * f) as u64)
}

/// «500mb», «2 gb», «1,5 gigas» → bytes.
fn tamano_en(n: &[String]) -> Option<u64> {
    for (i, w) in n.iter().enumerate() {
        let (num, unidad) = match w.find(|c: char| c.is_alphabetic()) {
            Some(p) if p > 0 => (w[..p].to_string(), w[p..].to_string()),
            _ => (w.clone(), n.get(i + 1).cloned().unwrap_or_default()),
        };
        if let Ok(v) = num.replace(',', ".").parse::<f64>() {
            if let Some(b) = bytes_de(v, &unidad) {
                return Some(b);
            }
        }
    }
    None
}

pub fn interpretar(original: &str, normal: &str) -> Option<Archivos> {
    let o: Vec<&str> = original.split_whitespace().collect();
    let limpio = normal.replace(['¿', '?', '!', '¡', ','], "");
    let n: Vec<&str> = limpio.split_whitespace().collect();
    if o.len() != n.len() || n.is_empty() {
        return None;
    }
    let t = n.join(" ");
    let tiene = |xs: &[&str]| n.iter().any(|w| xs.contains(w));

    // Lo último que se descargó / archivos recientes.
    let reciente = tiene(&[
        "ultimo",
        "ultimos",
        "ultimas",
        "reciente",
        "recientes",
        "hoy",
        "acabo",
        "ayer",
    ]);
    let de_descargas = tiene(&[
        "descargue",
        "baje",
        "descargas",
        "descargado",
        "descargados",
        "bajado",
        "bajados",
        "descargar",
        "bajar",
        "bajaste",
        "descargaste",
        "guarde",
        "modifique",
        "archivos",
    ]);
    if reciente && de_descargas && !tiene(&["borrar", "borra", "elimina"]) {
        let abrir = matches!(n[0], "abri" | "abrime" | "abre" | "abrir");
        let descargas = tiene(&[
            "descargue",
            "baje",
            "descargas",
            "descargado",
            "descargados",
            "bajado",
            "bajados",
            "descargar",
            "bajar",
            "bajaste",
            "descargaste",
        ]);
        let carpeta = n
            .iter()
            .position(|w| matches!(*w, "en" | "de"))
            .and_then(|p| unir(&o[p + 1..], &n[p + 1..], RELLENO_DESTINO))
            .filter(|c| !normalizar(c).starts_with("descarg"));
        return Some(Archivos::Recientes {
            descargas: descargas && carpeta.is_none(),
            carpeta,
            abrir,
        });
    }

    // Archivos pesados.
    let pesados = tiene(&["pesados", "pesadas", "grandes", "ocupan", "pesan"])
        || t.contains("mas espacio")
        || t.contains("ocupa mas")
        || (t.contains("mas de")
            && tiene(&["archivos"])
            && tiene(&["mb", "gb", "kb", "megas", "gigas"]));
    let es_espacio_libre = tiene(&["libre", "queda", "disco", "tengo", "disponible"]);
    if pesados && !es_espacio_libre && !t.starts_with("cuanto") {
        let palabras: Vec<String> = n.iter().map(|w| (*w).to_string()).collect();
        let minimo = tamano_en(&palabras).unwrap_or(100_000_000);
        let carpeta = n
            .iter()
            .rposition(|w| matches!(*w, "en" | "de" | "dentro"))
            .and_then(|p| unir(&o[p + 1..], &n[p + 1..], RELLENO_DESTINO))
            .filter(|c| {
                let pal: Vec<String> = normalizar(c).split(' ').map(str::to_string).collect();
                tamano_en(&pal).is_none()
                    && !matches!(
                        normalizar(c).as_str(),
                        "mi pc" | "la pc" | "pc" | "mi compu" | "la compu" | "compu"
                    )
            });
        return Some(Archivos::Grandes { carpeta, minimo });
    }

    let verbo = n[0];
    let (copiar, mover, renombrar, clitico) = (
        matches!(
            verbo,
            "copia" | "copiame" | "copiar" | "duplica" | "duplicame" | "duplicar"
        ),
        matches!(
            verbo,
            "mueve" | "moveme" | "move" | "mover" | "pasa" | "pasame"
        ),
        matches!(verbo, "renombra" | "renombrame" | "renombrar" | "rename"),
        matches!(
            verbo,
            "copialo"
                | "copiala"
                | "movelo"
                | "movela"
                | "renombralo"
                | "renombrala"
                | "pasalo"
                | "pasala"
        ),
    );
    if !(copiar || mover || renombrar || clitico) {
        return None;
    }
    let es_copia = copiar || matches!(verbo, "copialo" | "copiala");
    let es_ren = renombrar || matches!(verbo, "renombralo" | "renombrala");
    let separadores: &[&str] = if es_ren {
        &["a", "como", "por", "en"]
    } else {
        &["a", "al", "en", "hacia", "dentro", "adentro", "para"]
    };
    let sep = (1..n.len()).find(|&i| separadores.contains(&n[i]));
    // «pasa» sin destino no es de acá («pasame la ip»).
    if matches!(verbo, "pasa" | "pasame") && sep.is_none() {
        return None;
    }
    let (obj_o, obj_n, resto_o, resto_n): (&[&str], &[&str], &[&str], &[&str]) = match sep {
        Some(i) => (&o[1..i], &n[1..i], &o[i + 1..], &n[i + 1..]),
        None => (&o[1..], &n[1..], &[], &[]),
    };
    let origen = if clitico && obj_n.is_empty() {
        Some("eso".to_string())
    } else {
        unir(obj_o, obj_n, RELLENO_OBJETO)
    };
    if es_ren {
        let nuevo = unir(resto_o, resto_n, &["el", "la", "nombre", "de"]);
        return Some(Archivos::Renombrar { origen, nuevo });
    }
    let destino = unir(resto_o, resto_n, RELLENO_DESTINO);
    Some(if es_copia {
        Archivos::Copiar { origen, destino }
    } else {
        Archivos::Mover { origen, destino }
    })
}

fn oculto(p: &Path) -> bool {
    p.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Archivos de más de `minimo` bytes, hasta `profundidad` niveles, con tope de tiempo.
fn buscar_grandes(raiz: &Path, minimo: u64, limite: Duration) -> (Vec<(u64, PathBuf)>, bool) {
    let inicio = Instant::now();
    let mut pendientes = vec![(raiz.to_path_buf(), 0u32)];
    let mut hallados: Vec<(u64, PathBuf)> = Vec::new();
    let mut incompleto = false;
    while let Some((dir, nivel)) = pendientes.pop() {
        if inicio.elapsed() > limite {
            incompleto = true;
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(tipo) = e.file_type() else { continue };
            if tipo.is_symlink() {
                continue;
            }
            let p = e.path();
            if tipo.is_dir() {
                if nivel < 8 && !oculto(&p) {
                    pendientes.push((p, nivel + 1));
                }
            } else if let Ok(m) = e.metadata() {
                if m.len() >= minimo {
                    hallados.push((m.len(), p));
                }
            }
        }
    }
    hallados.sort_by_key(|h| std::cmp::Reverse(h.0));
    hallados.truncate(15);
    (hallados, incompleto)
}

impl<E: BufRead, S: Write> Pal<E, S> {
    pub fn pedir(&mut self, dato: Option<String>, pregunta: &str) -> io::Result<Option<String>> {
        if let Some(d) = dato {
            return Ok(Some(d));
        }
        if !self.conversando {
            self.decir(pregunta.trim_end())?;
            return Ok(None);
        }
        let r = self.preguntar(pregunta)?.unwrap_or_default();
        if r.trim().is_empty() {
            self.decir("Lo dejo ahí.")?;
            return Ok(None);
        }
        Ok(Some(r.trim().to_string()))
    }

    pub fn origen_de(&mut self, texto: &str) -> io::Result<Option<PathBuf>> {
        if ESO.contains(&normalizar(texto).as_str()) {
            return match self.ultimo_objeto.clone() {
                Some(p) if p.exists() => Ok(Some(p)),
                _ => {
                    self.decir("No tengo claro a qué te referís con «eso». Decime el nombre.")?;
                    Ok(None)
                }
            };
        }
        let d = if texto.contains(['\\', '/', ':']) {
            Destino::Ruta(texto.to_string())
        } else {
            Destino::Nombre(texto.to_string())
        };
        self.resolver(&d, false)
    }

    fn carpeta_de(&mut self, texto: &str) -> io::Result<Option<PathBuf>> {
        let o: Vec<&str> = texto.split_whitespace().collect();
        let n: Vec<String> = o.iter().map(|w| normalizar(w)).collect();
        let nr: Vec<&str> = n.iter().map(String::as_str).collect();
        let d = if texto.contains(['\\', '/', ':']) {
            Destino::Ruta(texto.to_string())
        } else {
            acciones::destino(&o, &nr).unwrap_or(Destino::Nombre(texto.to_string()))
        };
        self.resolver(&d, true)
    }

    pub fn archivos(&mut self, a: Archivos) -> io::Result<()> {
        match a {
            Archivos::Copiar { origen, destino } => self.copiar(origen, destino),
            Archivos::Mover { origen, destino } => self.mover(origen, destino),
            Archivos::Renombrar { origen, nuevo } => self.renombrar(origen, nuevo),
            Archivos::Recientes {
                descargas,
                carpeta,
                abrir,
            } => self.recientes(descargas, carpeta, abrir),
            Archivos::Grandes { carpeta, minimo } => self.grandes(carpeta, minimo),
        }
    }

    pub fn necesita_conversacion(&mut self) -> io::Result<bool> {
        if self.conversando {
            return Ok(false);
        }
        self.decir(
            "Esto hay que confirmarlo: usá Velin Pal en modo conversación (sin argumentos).",
        )?;
        Ok(true)
    }

    fn copiar(&mut self, origen: Option<String>, destino: Option<String>) -> io::Result<()> {
        if self.necesita_conversacion()? {
            return Ok(());
        }
        let Some(o) = self.pedir(origen, "¿Qué archivo querés copiar? ")? else {
            return Ok(());
        };
        let Some(origen) = self.origen_de(&o)? else {
            return Ok(());
        };
        if !origen.is_file() {
            return self.decir("Por ahora copio solo archivos, no carpetas.");
        }
        let Some(d) = self.pedir(destino, "¿A qué carpeta lo copio? ")? else {
            return Ok(());
        };
        let Some(carpeta) = self.carpeta_de(&d)? else {
            return Ok(());
        };
        let Some(nombre) = origen.file_name().map(|n| n.to_os_string()) else {
            return Ok(());
        };
        let destino = carpeta.join(&nombre);
        if acciones::es_de_sistema(&carpeta) {
            return self.decir("No copio nada a carpetas del sistema.");
        }
        if destino.exists() {
            return self.decir("Ya hay un archivo con ese nombre ahí. No lo piso.");
        }
        let tam = fs::metadata(&origen).map_or(0, |m| m.len());
        let pregunta = format!(
            "Copio «{}» ({}) a {}? (s/n) ",
            nombre.to_string_lossy(),
            acciones::humano(tam),
            carpeta.display()
        );
        if !self.si(&pregunta)? {
            return self.decir("Bueno, no copio nada.");
        }
        let hecho = fs::File::open(&origen).and_then(|mut f| {
            let mut g = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destino)?;
            io::copy(&mut f, &mut g)?;
            g.flush()
        });
        let bien = hecho.is_ok() && fs::metadata(&destino).is_ok_and(|m| m.len() == tam);
        crate::hacer::registrar(
            "copiar",
            &format!("{} -> {}", origen.display(), destino.display()),
            if bien { "ok" } else { "falló" },
        );
        match hecho {
            Ok(()) if bien => {
                self.ultimo_objeto = Some(destino.clone());
                self.decir(&format!("Listo: copié a {}", destino.display()))
            }
            Ok(()) => self.decir("Se copió pero el tamaño no coincide; revisalo."),
            Err(e) => self.decir(&format!(
                "No pude copiarlo: {e}. Si quedó un archivo incompleto en {}, borralo a mano (yo no borro).",
                carpeta.display()
            )),
        }
    }

    fn mover(&mut self, origen: Option<String>, destino: Option<String>) -> io::Result<()> {
        if self.necesita_conversacion()? {
            return Ok(());
        }
        let Some(o) = self.pedir(origen, "¿Qué querés mover? ")? else {
            return Ok(());
        };
        let Some(origen) = self.origen_de(&o)? else {
            return Ok(());
        };
        let Some(d) = self.pedir(destino, "¿A qué carpeta lo muevo? ")? else {
            return Ok(());
        };
        let Some(carpeta) = self.carpeta_de(&d)? else {
            return Ok(());
        };
        let Some(nombre) = origen.file_name().map(|n| n.to_os_string()) else {
            return Ok(());
        };
        let destino = carpeta.join(&nombre);
        if acciones::es_de_sistema(&origen) || acciones::es_de_sistema(&carpeta) {
            return self.decir("No muevo nada desde ni hacia carpetas del sistema.");
        }
        if destino.starts_with(&origen) {
            return self.decir("No puedo mover una carpeta adentro de sí misma.");
        }
        if destino.exists() {
            return self.decir("Ya hay algo con ese nombre ahí. No lo piso.");
        }
        let pregunta = format!(
            "Muevo «{}» a {}? (s/n) ",
            nombre.to_string_lossy(),
            carpeta.display()
        );
        if !self.si(&pregunta)? {
            return self.decir("Bueno, no muevo nada.");
        }
        let r = plataforma::mover_sin_pisar(&origen, &destino);
        let bien = r.is_ok() && destino.exists() && !origen.exists();
        crate::hacer::registrar(
            "mover",
            &format!("{} -> {}", origen.display(), destino.display()),
            if bien { "ok" } else { "falló" },
        );
        match r {
            Ok(()) => {
                self.ultimo_objeto = Some(destino.clone());
                self.decir(&format!("Listo: ahora está en {}", destino.display()))
            }
            Err(e) => self.decir(&format!(
                "No pude moverlo: {e}. (Entre discos distintos no puedo mover; copialo y borralo a mano.)"
            )),
        }
    }

    fn renombrar(&mut self, origen: Option<String>, nuevo: Option<String>) -> io::Result<()> {
        if self.necesita_conversacion()? {
            return Ok(());
        }
        let Some(o) = self.pedir(origen, "¿Qué querés renombrar? ")? else {
            return Ok(());
        };
        let Some(origen) = self.origen_de(&o)? else {
            return Ok(());
        };
        let Some(n) = self.pedir(nuevo, "¿Cómo se va a llamar? ")? else {
            return Ok(());
        };
        let mut nuevo = n.trim().to_string();
        // «foto1.jpg» a «perro» → «perro.jpg».
        if !nuevo.contains('.') {
            if let Some(ext) = origen.extension() {
                nuevo = format!("{nuevo}.{}", ext.to_string_lossy());
            }
        }
        if !acciones::nombre_valido(&nuevo) {
            return self.decir(
                "Ese nombre no me sirve: uso letras, números, espacios, punto, guion y paréntesis.",
            );
        }
        let Some(padre) = origen.parent() else {
            return Ok(());
        };
        if acciones::es_de_sistema(padre) {
            return self.decir("No renombro nada en carpetas del sistema.");
        }
        let destino = padre.join(&nuevo);
        if destino.exists() {
            return self.decir("Ya existe algo con ese nombre. No lo piso.");
        }
        let actual = origen
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !self.si(&format!("Renombro «{actual}» a «{nuevo}»? (s/n) "))? {
            return self.decir("Bueno, no cambio nada.");
        }
        let r = plataforma::mover_sin_pisar(&origen, &destino);
        let bien = r.is_ok() && destino.exists();
        crate::hacer::registrar(
            "renombrar",
            &format!("{} -> {}", origen.display(), destino.display()),
            if bien { "ok" } else { "falló" },
        );
        match r {
            Ok(()) => {
                self.ultimo_objeto = Some(destino);
                self.decir("Listo.")
            }
            Err(e) => self.decir(&format!("No pude renombrarlo: {e}")),
        }
    }

    fn recientes(
        &mut self,
        descargas: bool,
        carpeta: Option<String>,
        abrir: bool,
    ) -> io::Result<()> {
        let dir = if let Some(c) = carpeta {
            match self.carpeta_de(&c)? {
                Some(d) => d,
                None => return Ok(()),
            }
        } else if descargas {
            match plataforma::carpeta(Carpeta::Descargas) {
                Some(d) => d,
                None => return self.decir("No encuentro tu carpeta de Descargas."),
            }
        } else {
            self.cwd.clone()
        };
        let mut v: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .filter_map(|e| {
                        let m = e.metadata().ok()?;
                        m.is_file().then(|| {
                            (
                                m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                                m.len(),
                                e.path(),
                            )
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if v.is_empty() {
            return self.decir(&format!("No hay archivos en {}.", dir.display()));
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.truncate(10);
        if abrir {
            let (_, _, p) = &v[0];
            if es_programa(p) {
                self.decir(&format!(
                    "Lo último es un programa ({}): no lo ejecuto desde acá.",
                    p.display()
                ))?;
            } else {
                let r = plataforma::abrir_ruta(p);
                crate::hacer::registrar(
                    "abrir",
                    &p.display().to_string(),
                    if r.is_ok() { "ok" } else { "falló" },
                );
                match r {
                    Ok(()) => self.decir(&format!("Abriendo {}.", p.display()))?,
                    Err(e) => self.decir(&format!("No pude abrirlo: {e}"))?,
                }
            }
            self.ultimo_objeto = Some(p.clone());
            return Ok(());
        }
        self.decir(&format!("Lo más reciente en {}:", dir.display()))?;
        let ahora = SystemTime::now();
        for (i, (t, tam, p)) in v.iter().enumerate() {
            let nombre = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let edad = ahora.duration_since(*t).map_or("recién".to_string(), hace);
            self.decir(&format!(
                "  {}) {nombre}  ({}, hace {edad})",
                i + 1,
                acciones::humano(*tam)
            ))?;
        }
        self.ultimo_objeto = Some(v[0].2.clone());
        self.ultimos = v.into_iter().map(|x| x.2).collect();
        self.decir("(«abrí el 1» abre el primero; «abrilo» también.)")
    }

    fn grandes(&mut self, carpeta: Option<String>, minimo: u64) -> io::Result<()> {
        let dir = match carpeta {
            Some(c) => match self.carpeta_de(&c)? {
                Some(d) => d,
                None => return Ok(()),
            },
            None => self.cwd.clone(),
        };
        self.decir(&format!(
            "Buscando archivos de más de {} en {}…",
            acciones::humano(minimo),
            dir.display()
        ))?;
        self.salida.flush()?;
        let (v, incompleto) = buscar_grandes(&dir, minimo, Duration::from_secs(10));
        if v.is_empty() {
            return self.decir("No encontré archivos así de grandes.");
        }
        for (i, (tam, p)) in v.iter().enumerate() {
            self.decir(&format!(
                "  {}) {:>9}  {}",
                i + 1,
                acciones::humano(*tam),
                p.display()
            ))?;
        }
        if incompleto {
            self.decir("(Corté la búsqueda por tiempo: puede haber más.)")?;
        }
        self.ultimos = v.into_iter().map(|x| x.1).collect();
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn a(t: &str) -> Option<Archivos> {
        interpretar(t, &normalizar(t))
    }
    fn s(x: &str) -> Option<String> {
        Some(x.to_string())
    }

    #[test]
    fn copiar_mover_renombrar() {
        assert_eq!(
            a("copiá informe.pdf a Documentos"),
            Some(Archivos::Copiar {
                origen: s("informe.pdf"),
                destino: s("Documentos")
            })
        );
        assert_eq!(
            a("mové el archivo foto 1.jpg a la carpeta de fotos"),
            Some(Archivos::Mover {
                origen: s("foto 1.jpg"),
                destino: s("fotos")
            })
        );
        assert_eq!(
            a("movelo al escritorio"),
            Some(Archivos::Mover {
                origen: s("eso"),
                destino: s("escritorio")
            })
        );
        assert_eq!(
            a("renombrá foto1.jpg a perro"),
            Some(Archivos::Renombrar {
                origen: s("foto1.jpg"),
                nuevo: s("perro")
            })
        );
        assert_eq!(
            a("copiá informe.pdf"),
            Some(Archivos::Copiar {
                origen: s("informe.pdf"),
                destino: None
            })
        );
        assert_eq!(a("pasame la ip"), None);
        assert_eq!(a("abrí paint"), None);
    }

    #[test]
    fn recientes_y_grandes() {
        assert_eq!(
            a("qué bajé hoy"),
            Some(Archivos::Recientes {
                descargas: true,
                carpeta: None,
                abrir: false
            })
        );
        assert_eq!(
            a("abrí lo último que descargué"),
            Some(Archivos::Recientes {
                descargas: true,
                carpeta: None,
                abrir: true
            })
        );
        assert_eq!(
            a("mostrame los últimos archivos de documentos"),
            Some(Archivos::Recientes {
                descargas: false,
                carpeta: s("documentos"),
                abrir: false
            })
        );
        assert_eq!(
            a("archivos de más de 500 mb en descargas"),
            Some(Archivos::Grandes {
                carpeta: s("descargas"),
                minimo: 500_000_000
            })
        );
        assert_eq!(
            a("qué archivos ocupan más espacio"),
            Some(Archivos::Grandes {
                carpeta: None,
                minimo: 100_000_000
            })
        );
        assert_eq!(
            a("archivos de más de 1 mb"),
            Some(Archivos::Grandes {
                carpeta: None,
                minimo: 1_000_000
            })
        );
        assert_eq!(a("cuánto espacio libre tengo"), None);
        assert_eq!(a("cuánto pesa esta carpeta"), None);
    }

    #[test]
    fn busca_grandes_en_una_carpeta() {
        let d = std::env::temp_dir().join(format!("vp-grandes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("sub")).unwrap();
        fs::write(d.join("chico.txt"), vec![0u8; 10]).unwrap();
        fs::write(d.join("sub/grande.bin"), vec![0u8; 5000]).unwrap();
        let (v, inc) = buscar_grandes(&d, 1000, Duration::from_secs(5));
        assert!(!inc);
        assert_eq!(v.len(), 1);
        assert!(v[0].1.ends_with("grande.bin"));
        let _ = fs::remove_dir_all(&d);
    }
}
