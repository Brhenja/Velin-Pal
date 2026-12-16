//! Ejecuta las acciones de `acciones.rs` sobre la carpeta actual de la sesión.

use crate::acciones::{self, Accion, Cmd, Destino};
use crate::orden::{normalizar, Carpeta};
use crate::{archivo_datos, es_programa, plataforma, Pal};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

/// Anota una operación en `registro.log` (una línea por operación).
pub fn registrar(accion: &str, detalle: &str, resultado: &str) {
    let Some(ruta) = archivo_datos("registro.log") else {
        return;
    };
    if let Some(d) = ruta.parent() {
        let _ = fs::create_dir_all(d);
    }
    let segundos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let limpio = |s: &str| s.replace(['\n', '\r', '|'], " ");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(ruta) {
        let _ = writeln!(
            f,
            "{segundos}|{}|{}|{}",
            limpio(accion),
            limpio(detalle),
            limpio(resultado)
        );
    }
}

impl<E: BufRead, S: Write> Pal<E, S> {
    /// Carpeta donde empieza la sesión.
    pub fn carpeta_inicial() -> PathBuf {
        plataforma::carpeta(crate::orden::Carpeta::Personal)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Ejecuta la acción. `false` si no era para esta carpeta (para seguir con el camino normal).
    pub fn accion(&mut self, a: Accion) -> io::Result<bool> {
        match a {
            Accion::Donde => {
                let m = format!("Estás en {}", self.cwd.display());
                self.decir(&m)?;
            }
            Accion::Ir(d) => self.ir(&d)?,
            Accion::Listar(d) => self.listar_carpeta(d.as_ref())?,
            Accion::Pesar(d) => self.pesar(d.as_ref())?,
            Accion::CrearCarpeta(n) => self.crear(&n, None, true)?,
            Accion::CrearArchivo { nombre, texto } => self.crear(&nombre, texto.as_deref(), false)?,
            Accion::AbrirEntrada(n) => return self.abrir_entrada(&n),
            Accion::Comando(c) => self.comando(&c)?,
            Accion::ComandoDesconocido => self.decir(
                "No ejecuto texto libre como comando: es una regla de seguridad. Puedo correr estos, \
                 que son de lectura: «mi ip», «espacio libre», «ram libre», «procesos», \
                 «versión del sistema», «quién soy», «cómo se llama mi compu» y «ping a <sitio>».",
            )?,
        }
        Ok(true)
    }

    /// La ruta a la que apunta un destino, o `None` (avisando por qué).
    /// No hay nada con ese nombre: propone el parecido («adescargas» → «Descargas»).
    fn sugerir(&mut self, n: &str, solo_carpetas: bool) -> io::Result<Option<PathBuf>> {
        let mut candidatos: Vec<(String, PathBuf)> = fs::read_dir(&self.cwd)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
                    .filter(|(_, p)| !solo_carpetas || p.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        if solo_carpetas {
            for (nombre, c) in [
                ("Descargas", Carpeta::Descargas),
                ("Escritorio", Carpeta::Escritorio),
                ("Documentos", Carpeta::Documentos),
                ("Imágenes", Carpeta::Imagenes),
                ("Música", Carpeta::Musica),
                ("Videos", Carpeta::Videos),
            ] {
                if let Some(p) = plataforma::carpeta(c) {
                    candidatos.push((nombre.to_string(), p));
                }
            }
        }
        let nombres: Vec<String> = candidatos.iter().map(|c| c.0.clone()).collect();
        if let Some(mejor) = acciones::parecido(n, &nombres).cloned() {
            if self.conversando
                && self.si(&format!(
                    "No encuentro «{n}». ¿Quisiste decir «{mejor}»? (s/n) "
                ))?
            {
                return Ok(candidatos.into_iter().find(|c| c.0 == mejor).map(|c| c.1));
            }
            if !self.conversando {
                self.decir(&format!("No encuentro «{n}». ¿Quisiste decir «{mejor}»?"))?;
                return Ok(None);
            }
            self.decir("Bueno, no hago nada.")?;
            return Ok(None);
        }
        let m = format!("No encuentro «{n}» en {}.", self.cwd.display());
        self.decir(&m)?;
        Ok(None)
    }

    pub fn resolver(&mut self, d: &Destino, solo_carpetas: bool) -> io::Result<Option<PathBuf>> {
        let ruta = match d {
            Destino::Arriba => match self.cwd.parent() {
                Some(p) => p.to_path_buf(),
                None => {
                    self.decir("Ya estás en la carpeta de más arriba.")?;
                    return Ok(None);
                }
            },
            Destino::Carpeta(c) => match plataforma::carpeta(*c) {
                Some(p) => p,
                None => {
                    self.decir(&format!("No encontré {}.", c.nombre()))?;
                    return Ok(None);
                }
            },
            Destino::Ruta(r) => {
                let r = r.trim_matches('"');
                let p = if let Some(resto) = r.strip_prefix('~') {
                    let base = Self::carpeta_inicial();
                    base.join(resto.trim_start_matches(['/', '\\']))
                } else {
                    PathBuf::from(r)
                };
                if p.is_absolute() {
                    p
                } else {
                    self.cwd.join(p)
                }
            }
            Destino::Nombre(n) => {
                let mut v = acciones::entradas_como(&self.cwd, n, solo_carpetas);
                match v.len() {
                    0 => match self.sugerir(n, solo_carpetas)? {
                        Some(p) => p,
                        None => return Ok(None),
                    },
                    1 => v.remove(0),
                    _ => {
                        v.truncate(10);
                        self.decir("Hay varias parecidas:")?;
                        for (i, p) in v.iter().enumerate() {
                            let nombre = p
                                .file_name()
                                .map(|x| x.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            self.decir(&format!("  {}) {nombre}", i + 1))?;
                        }
                        if !self.conversando {
                            return Ok(None);
                        }
                        let eleccion = self
                            .preguntar("¿Cuál? (número; Enter = ninguna) ")?
                            .and_then(|r| r.trim().parse::<usize>().ok());
                        match eleccion
                            .and_then(|n| n.checked_sub(1))
                            .and_then(|i| v.get(i))
                        {
                            Some(p) => p.clone(),
                            None => {
                                self.decir("Bueno, no hago nada.")?;
                                return Ok(None);
                            }
                        }
                    }
                }
            }
        };
        if !ruta.exists() {
            self.decir(&format!("No existe {}.", ruta.display()))?;
            return Ok(None);
        }
        Ok(Some(ruta))
    }

    fn ir(&mut self, d: &Destino) -> io::Result<()> {
        let Some(ruta) = self.resolver(d, true)? else {
            return Ok(());
        };
        if !ruta.is_dir() {
            return self.decir("Eso no es una carpeta.");
        }
        registrar("ir", &ruta.display().to_string(), "ok");
        self.ultimo_objeto = Some(ruta.clone());
        self.cwd = ruta;
        let m = format!("Ahora estás en {}", self.cwd.display());
        self.decir(&m)
    }

    fn listar_carpeta(&mut self, d: Option<&Destino>) -> io::Result<()> {
        let carpeta = match d {
            None => self.cwd.clone(),
            Some(d) => match self.resolver(d, true)? {
                Some(r) if r.is_dir() => r,
                Some(_) => return self.decir("Eso no es una carpeta."),
                None => return Ok(()),
            },
        };
        self.ultimo_objeto = Some(carpeta.clone());
        let Ok(rd) = fs::read_dir(&carpeta) else {
            return self.decir(&format!("No pude leer {}.", carpeta.display()));
        };
        let mut v: Vec<(bool, String, u64)> = rd
            .flatten()
            .map(|e| {
                let meta = e.metadata().ok();
                (
                    meta.as_ref().is_some_and(fs::Metadata::is_dir),
                    e.file_name().to_string_lossy().into_owned(),
                    meta.map_or(0, |m| m.len()),
                )
            })
            .collect();
        v.sort_by_key(|(dir, n, _)| (!*dir, normalizar(n)));
        let carpetas = v.iter().filter(|x| x.0).count();
        self.decir(&format!(
            "{}: {carpetas} carpetas, {} archivos",
            carpeta.display(),
            v.len() - carpetas
        ))?;
        for (dir, n, t) in v.iter().take(40) {
            if *dir {
                self.decir(&format!("  [carpeta] {n}"))?;
            } else {
                self.decir(&format!("  {n}  ({})", acciones::humano(*t)))?;
            }
        }
        if v.len() > 40 {
            self.decir(&format!("  … y {} más", v.len() - 40))?;
        }
        Ok(())
    }

    fn pesar(&mut self, d: Option<&Destino>) -> io::Result<()> {
        let ruta = match d {
            None => self.cwd.clone(),
            Some(d) => match self.resolver(d, false)? {
                Some(r) => r,
                None => return Ok(()),
            },
        };
        self.ultimo_objeto = Some(ruta.clone());
        let m = acciones::medir(&ruta, Duration::from_secs(8));
        let nombre = ruta.file_name().map_or_else(
            || ruta.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let mas = if m.incompleta { "al menos " } else { "" };
        let detalle = if ruta.is_dir() {
            format!(" ({} archivos, {} carpetas)", m.archivos, m.carpetas)
        } else {
            String::new()
        };
        registrar("pesar", &ruta.display().to_string(), &m.bytes.to_string());
        self.decir(&format!(
            "«{nombre}» pesa {mas}{}{detalle}.",
            acciones::humano(m.bytes)
        ))?;
        if m.incompleta {
            self.decir("(Corté la cuenta por tiempo: es un mínimo.)")?;
        }
        Ok(())
    }

    fn crear(&mut self, nombre: &str, texto: Option<&str>, carpeta: bool) -> io::Result<()> {
        if !acciones::nombre_valido(nombre) {
            return self.decir(
                "Ese nombre no me sirve: uso letras, números, espacios, punto, guion y paréntesis, \
                 sin barras ni «..».",
            );
        }
        if acciones::es_de_sistema(&self.cwd) {
            return self
                .decir("No creo nada en carpetas del sistema. Andá primero a otra carpeta.");
        }
        let destino = self.cwd.join(nombre.trim());
        if destino.exists() {
            return self.decir("Ya existe algo con ese nombre. No lo piso.");
        }
        if texto.is_some_and(|t| t.chars().count() > 10_000) {
            return self.decir("Ese texto es demasiado largo para mí (máximo 10.000 caracteres).");
        }
        let que = if carpeta { "la carpeta" } else { "el archivo" };
        let aviso = format!(
            "Creo {que} «{}» en {}? (s/n) ",
            nombre.trim(),
            self.cwd.display()
        );
        if self.conversando && !self.si(&aviso)? {
            return self.decir("Bueno, no creo nada.");
        }
        if !self.conversando {
            return self
                .decir("Para crear algo hace falta que lo confirmes: usá el modo conversación.");
        }
        let hecho: io::Result<()> = if carpeta {
            fs::create_dir(&destino)
        } else {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destino)
                .and_then(|mut f| f.write_all(texto.unwrap_or("").as_bytes()))
        };
        let verificado = match &hecho {
            Ok(()) if carpeta => destino.is_dir(),
            Ok(()) => {
                fs::metadata(&destino).is_ok_and(|m| m.len() == texto.map_or(0, |t| t.len() as u64))
            }
            Err(_) => false,
        };
        let r = if verificado { "ok" } else { "falló" };
        registrar(
            if carpeta {
                "crear carpeta"
            } else {
                "crear archivo"
            },
            &destino.display().to_string(),
            r,
        );
        match hecho {
            Ok(()) if verificado => {
                self.ultimo_objeto = Some(destino.clone());
                self.decir(&format!("Listo: creé {}.", destino.display()))
            }
            Ok(()) => self.decir("Se creó pero no pude comprobar que quedó bien."),
            Err(e) => self.decir(&format!("No pude crearlo: {e}")),
        }
    }

    fn abrir_entrada(&mut self, nombre: &str) -> io::Result<bool> {
        let buscado = normalizar(nombre);
        let v: Vec<PathBuf> = acciones::entradas_como(&self.cwd, nombre, false)
            .into_iter()
            .filter(|p| {
                let completo = p.file_name().map(|n| normalizar(&n.to_string_lossy()));
                let sin_ext = p.file_stem().map(|n| normalizar(&n.to_string_lossy()));
                completo.as_deref() == Some(&buscado) || sin_ext.as_deref() == Some(&buscado)
            })
            .collect();
        let [ruta] = v.as_slice() else {
            if v.len() > 1 {
                self.decir(
                    "Hay varios con ese nombre. Decime el nombre completo, con la extensión.",
                )?;
                return Ok(true);
            }
            return Ok(false);
        };
        if es_programa(ruta) {
            self.decir(
                "Ese es un programa o un script: no lo ejecuto desde acá. \
                 Si es una aplicación, pedime «abrí <nombre>» y lo confirmamos.",
            )?;
            return Ok(true);
        }
        self.ultimo_objeto = Some(ruta.clone());
        let r = plataforma::abrir_ruta(ruta);
        registrar(
            "abrir",
            &ruta.display().to_string(),
            if r.is_ok() { "ok" } else { "falló" },
        );
        match r {
            Ok(()) => self.decir(&format!("Abriendo {}.", ruta.display()))?,
            Err(e) => self.decir(&format!("No pude abrirlo: {e}"))?,
        }
        Ok(true)
    }

    /// «abrila», «cuánto pesa eso», «entrá ahí», «qué hay adentro»: se refieren a lo último
    /// de lo que se habló. Devuelve `false` si la frase no es de ese tipo.
    pub fn sobre_objeto(&mut self, normal: &str) -> io::Result<bool> {
        const REFERENCIA: &[&str] = &["eso", "esa", "ese", "ahi", "alli", "adentro"];
        const RELLENO: &[&str] = &[
            "la", "lo", "a", "al", "en", "de", "que", "hay", "tiene", "carpeta", "archivo", "me",
            "por", "favor", "cuanto", "pesa", "ocupa", "mostrame", "dentro", "y", "ahora", "entra",
            "entrar", "anda", "abri", "abrime", "metete", "ir", "vamos", "tamano", "peso", "mide",
        ];
        const CLITICOS: &[&str] = &[
            "abrila",
            "abrilo",
            "pesala",
            "pesalo",
            "entrala",
            "entralo",
            "listala",
            "listalo",
            "mostramela",
            "mostramelo",
        ];
        let Some(objeto) = self.ultimo_objeto.clone() else {
            return Ok(false);
        };
        let limpio = normal.replace(['¿', '?', '!', '.', ','], "");
        let n: Vec<&str> = limpio.split_whitespace().collect();
        let Some(&verbo) = n.first() else {
            return Ok(false);
        };
        let clitico = CLITICOS.contains(&verbo);
        if !(clitico || n.iter().any(|w| REFERENCIA.contains(w)))
            || !n
                .iter()
                .all(|w| REFERENCIA.contains(w) || RELLENO.contains(w) || *w == verbo)
        {
            return Ok(false);
        }
        let ruta = objeto.display().to_string();
        let destino = Destino::Ruta(ruta);
        if n.iter()
            .any(|w| matches!(*w, "pesa" | "ocupa" | "peso" | "tamano" | "mide"))
            || matches!(verbo, "pesala" | "pesalo")
        {
            self.pesar(Some(&destino))?;
        } else if matches!(verbo, "abri" | "abrime" | "abrila" | "abrilo") {
            if es_programa(&objeto) {
                self.decir("Ese es un programa o un script: no lo ejecuto desde acá.")?;
            } else {
                let r = plataforma::abrir_ruta(&objeto);
                registrar(
                    "abrir",
                    &objeto.display().to_string(),
                    if r.is_ok() { "ok" } else { "falló" },
                );
                match r {
                    Ok(()) => self.decir(&format!("Abriendo {}.", objeto.display()))?,
                    Err(e) => self.decir(&format!("No pude abrirlo: {e}"))?,
                }
            }
        } else if matches!(
            verbo,
            "entra" | "entrar" | "anda" | "metete" | "ir" | "vamos" | "entrala" | "entralo"
        ) {
            let carpeta = if objeto.is_dir() {
                objeto
            } else {
                objeto.parent().map_or(objeto.clone(), PathBuf::from)
            };
            self.ir(&Destino::Ruta(carpeta.display().to_string()))?;
        } else if matches!(
            verbo,
            "listala" | "listalo" | "que" | "mostrame" | "mostramela" | "mostramelo"
        ) {
            let carpeta = if objeto.is_dir() {
                objeto
            } else {
                objeto.parent().map_or(objeto.clone(), PathBuf::from)
            };
            self.listar_carpeta(Some(&Destino::Ruta(carpeta.display().to_string())))?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn comando(&mut self, c: &Cmd) -> io::Result<()> {
        let (prog, args) = acciones::linea(c);
        let resumen = format!("{prog} {}", args.join(" "));
        match acciones::correr(c, Duration::from_secs(10)) {
            Ok((salida, bien)) => {
                registrar(
                    "comando",
                    resumen.trim(),
                    if bien { "ok" } else { "con error" },
                );
                let salida = acciones::resumir(c, &salida).unwrap_or(salida);
                let lineas: Vec<&str> = salida.lines().filter(|l| !l.trim().is_empty()).collect();
                for l in lineas.iter().take(40) {
                    let corta: String = l.chars().take(160).collect();
                    self.decir(&corta)?;
                }
                if lineas.len() > 40 {
                    self.decir(&format!("… y {} líneas más", lineas.len() - 40))?;
                }
                if lineas.is_empty() {
                    self.decir("(Sin salida.)")?;
                }
                if !bien {
                    self.decir("(El comando terminó con error.)")?;
                }
                Ok(())
            }
            Err(e) => {
                registrar("comando", resumen.trim(), &format!("falló: {e}"));
                self.decir(&format!("No pude: {e}"))
            }
        }
    }
}
