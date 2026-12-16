//! Portapapeles, comprimir y descomprimir (zip), mostrar un archivo en su carpeta, abrir con
//! otro programa y arrancar con Windows.
//!
//! Seguridad: los programas que se ejecutan son una lista cerrada (`clip`, `tar`, `zip`,
//! `explorer`, el editor elegido de una lista), con rutas fijas del sistema en Windows, sin
//! intérprete de comandos, y los datos van como argumentos aparte (nunca se arma una línea de
//! comandos con texto del usuario). Nunca se borra ni se pisa nada: los zip y las carpetas
//! extraídas llevan un nombre que no exista. Lo que modifica algo pide confirmación.

use crate::acciones;
use crate::orden::normalizar;
use crate::Pal;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Util {
    RutaAlPortapapeles(Option<String>),
    VerPortapapeles,
    TextoAlPortapapeles(String),
    Comprimir(Option<String>),
    Descomprimir(Option<String>),
    MostrarEnCarpeta(String),
    AbrirCon { objeto: String, programa: String },
    Arranque(Option<bool>),
}

const RELLENO: &[&str] = &[
    "el", "la", "los", "las", "archivo", "carpeta", "un", "una", "zip", "de", "del", "mi", "en",
    "este", "esta", "esto", "el", "archivo",
];

fn objeto(o: &[&str], n: &[&str]) -> Option<String> {
    let ini = n.iter().position(|w| !RELLENO.contains(w))?;
    let t = o[ini..]
        .join(" ")
        .trim_matches(|c: char| c == '"' || c == '\'' || c == ',')
        .to_string();
    (!t.is_empty()).then_some(t)
}

pub fn interpretar(original: &str, normal: &str) -> Option<Util> {
    let n: Vec<&str> = normal.split_whitespace().collect();
    let o: Vec<&str> = original.split_whitespace().collect();
    if n.len() < 2 || n.len() != o.len() {
        // «¿» o signos pegados pueden desalinear: sin alineación no se interpreta.
        return None;
    }
    let tiene = |ws: &[&str]| ws.iter().any(|w| n.contains(w));
    let verbo = n[0];

    // Arranque con el sistema.
    let arranque = normal.contains("con windows")
        || normal.contains("al iniciar")
        || normal.contains("al inicio")
        || normal.contains("inicio de windows")
        || normal.contains("al prender la compu")
        || normal.contains("al encender la compu");
    if arranque
        && (tiene(&[
            "inicia",
            "iniciate",
            "inicies",
            "arranca",
            "arranque",
            "arranques",
            "abrite",
            "abras",
            "abre",
            "inicie",
            "sacate",
            "quitate",
            "deja",
            "desactiva",
            "activa",
            "ponete",
            "agregate",
        ]) || verbo == "no")
    {
        let apagar = verbo == "no"
            || tiene(&["sacate", "quitate", "desactiva", "deja"])
            || normal.contains("no arranques")
            || normal.contains("no te abras")
            || normal.contains("no inicies");
        return Some(Util::Arranque(Some(!apagar)));
    }

    // Portapapeles.
    if normal.contains("portapapeles") {
        if tiene(&[
            "que", "mostra", "mostrame", "ver", "leer", "leeme", "tengo", "hay",
        ]) && !matches!(verbo, "copia" | "copiame" | "pone" | "guarda")
        {
            return Some(Util::VerPortapapeles);
        }
        if let (true, Some(p)) = (
            verbo == "copia" || verbo == "copiame",
            n.iter().position(|w| *w == "portapapeles"),
        ) {
            let ini = p + 1;
            if ini < n.len() {
                return Some(Util::TextoAlPortapapeles(o[ini..].join(" ")));
            }
        }
        if matches!(verbo, "pone" | "poneme" | "guarda") {
            if let Some(fin) = n.iter().rposition(|w| *w == "en") {
                if fin > 1 {
                    return Some(Util::TextoAlPortapapeles(o[1..fin].join(" ")));
                }
            }
        }
    }
    if matches!(verbo, "copia" | "copiame" | "copiar")
        && tiene(&["ruta", "direccion", "path"])
        && !tiene(&["a", "al"])
    {
        let obj = n
            .iter()
            .position(|w| matches!(*w, "de" | "del"))
            .and_then(|p| objeto(&o[p + 1..], &n[p + 1..]))
            .filter(|t| {
                !matches!(
                    normalizar(t).as_str(),
                    "aca" | "aqui" | "ahi" | "esta carpeta" | "esta"
                )
            });
        return Some(Util::RutaAlPortapapeles(obj));
    }
    if normal == "que tengo copiado"
        || normal == "que copie"
        || normal == "que tengo en el portapapeles"
    {
        return Some(Util::VerPortapapeles);
    }

    // Comprimir y descomprimir.
    if matches!(
        verbo,
        "comprimi" | "comprime" | "comprimir" | "zipea" | "zipeame" | "zipear" | "empaqueta"
    ) {
        return Some(Util::Comprimir(objeto(&o[1..], &n[1..])));
    }
    if matches!(verbo, "hace" | "crea" | "armame" | "arma" | "genera")
        && tiene(&["zip"])
        && !tiene(&["con"])
    {
        let p = n.iter().position(|w| *w == "zip")?;
        return Some(Util::Comprimir(objeto(&o[p + 1..], &n[p + 1..])));
    }
    if matches!(
        verbo,
        "descomprimi"
            | "descomprime"
            | "descomprimir"
            | "extrae"
            | "extraer"
            | "unzip"
            | "deszipea"
            | "deszipear"
            | "desempaqueta"
    ) {
        return Some(Util::Descomprimir(objeto(&o[1..], &n[1..])));
    }

    // Mostrar en su carpeta.
    if matches!(
        verbo,
        "abri" | "abre" | "mostra" | "mostrame" | "revela" | "abrime"
    ) {
        for marca in [
            "carpeta donde esta",
            "carpeta que contiene",
            "donde esta",
            "carpeta de",
        ] {
            if let Some(pos) = normal.find(marca) {
                let ini =
                    normal[..pos].split_whitespace().count() + marca.split_whitespace().count();
                if let Some(obj) = objeto(&o[ini..], &n[ini..]) {
                    // «la carpeta de descargas» es una carpeta, no un archivo.
                    let es_archivo = obj.rsplit_once('.').is_some_and(|(b, e)| {
                        !b.is_empty()
                            && !e.is_empty()
                            && e.len() <= 5
                            && e.chars().all(|c| c.is_ascii_alphanumeric())
                    });
                    if marca != "carpeta de" || es_archivo {
                        return Some(Util::MostrarEnCarpeta(obj));
                    }
                }
            }
        }
        if let Some(pos) = normal.find(" en el explorador") {
            let fin = normal[..pos].split_whitespace().count();
            if fin > 1 {
                if let Some(obj) = objeto(&o[1..fin], &n[1..fin]) {
                    return Some(Util::MostrarEnCarpeta(obj));
                }
            }
        }
    }
    if matches!(verbo, "revela" | "localiza") && n.len() > 1 {
        return objeto(&o[1..], &n[1..]).map(Util::MostrarEnCarpeta);
    }

    // Abrir con otro programa.
    if matches!(verbo, "abri" | "abre" | "abrime" | "abrir") {
        if let Some(p) = n.iter().position(|w| *w == "con") {
            if p > 1 && p + 1 < n.len() {
                let obj = objeto(&o[1..p], &n[1..p])?;
                let prog = n[p + 1..]
                    .iter()
                    .filter(|w| !matches!(**w, "el" | "la" | "programa"))
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" ");
                if !prog.is_empty() {
                    return Some(Util::AbrirCon {
                        objeto: obj,
                        programa: prog,
                    });
                }
            }
        }
    }
    None
}

// ------------------------------------------------------------------ Sistema

#[cfg(windows)]
fn sistema32() -> PathBuf {
    let raiz =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    raiz.join("System32")
}

#[cfg(windows)]
fn sin_ventana(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn sin_ventana(c: &mut Command) -> &mut Command {
    c
}

/// Corre un programa con plazo, sin salida; devuelve si terminó bien.
fn correr(mut c: Command, plazo: Duration) -> Result<bool, String> {
    sin_ventana(&mut c);
    let mut hijo = c
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("No pude ejecutarlo: {e}"))?;
    let ini = Instant::now();
    loop {
        match hijo.try_wait() {
            Ok(Some(e)) => return Ok(e.success()),
            Err(e) => return Err(e.to_string()),
            Ok(None) if ini.elapsed() > plazo => {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err("Tardó demasiado y lo corté.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

pub fn escribir_portapapeles(texto: &str) -> Result<(), String> {
    #[cfg(windows)]
    let candidatos: Vec<(PathBuf, Vec<&str>)> = vec![(sistema32().join("clip.exe"), vec![])];
    #[cfg(not(windows))]
    let candidatos: Vec<(PathBuf, Vec<&str>)> = vec![
        (PathBuf::from("wl-copy"), vec![]),
        (PathBuf::from("xclip"), vec!["-selection", "clipboard"]),
        (PathBuf::from("xsel"), vec!["-ib"]),
    ];
    for (prog, args) in candidatos {
        let mut c = Command::new(&prog);
        c.args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        sin_ventana(&mut c);
        let Ok(mut hijo) = c.spawn() else { continue };
        if let Some(mut e) = hijo.stdin.take() {
            #[cfg(windows)]
            {
                // clip.exe entiende UTF-16 con marca de orden de bytes.
                let mut b = vec![0xFF, 0xFE];
                for u in texto.encode_utf16() {
                    b.extend_from_slice(&u.to_le_bytes());
                }
                let _ = e.write_all(&b);
            }
            #[cfg(not(windows))]
            {
                let _ = e.write_all(texto.as_bytes());
            }
        }
        return match hijo.wait() {
            Ok(s) if s.success() => Ok(()),
            _ => Err("El portapapeles no aceptó el texto.".into()),
        };
    }
    Err(
        "No encuentro cómo usar el portapapeles (en Linux hace falta wl-copy, xclip o xsel)."
            .into(),
    )
}

pub fn leer_portapapeles() -> Result<String, String> {
    #[cfg(windows)]
    let candidatos: Vec<(PathBuf, Vec<&str>)> = vec![(
        sistema32().join(r"WindowsPowerShell\v1.0\powershell.exe"),
        vec![
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Get-Clipboard -Raw",
        ],
    )];
    #[cfg(not(windows))]
    let candidatos: Vec<(PathBuf, Vec<&str>)> = vec![
        (PathBuf::from("wl-paste"), vec!["-n"]),
        (
            PathBuf::from("xclip"),
            vec!["-selection", "clipboard", "-o"],
        ),
        (PathBuf::from("xsel"), vec!["-ob"]),
    ];
    for (prog, args) in candidatos {
        let mut c = Command::new(&prog);
        c.args(&args).stdin(Stdio::null()).stderr(Stdio::null());
        sin_ventana(&mut c);
        let Ok(salida) = c.output() else { continue };
        if salida.status.success() {
            let t = String::from_utf8_lossy(&salida.stdout);
            return Ok(t.trim_start_matches('\u{feff}').trim_end().to_string());
        }
        return Err("No pude leer el portapapeles.".into());
    }
    Err(
        "No encuentro cómo leer el portapapeles (en Linux hace falta wl-paste, xclip o xsel)."
            .into(),
    )
}

/// Un zip o una carpeta que todavía no existen: `base`, `base (2)`, `base (3)`…
pub fn nombre_libre(carpeta: &Path, base: &str, ext: &str) -> PathBuf {
    let con = |n: &str| {
        if ext.is_empty() {
            n.to_string()
        } else {
            format!("{n}.{ext}")
        }
    };
    let mut p = carpeta.join(con(base));
    let mut i = 2;
    while p.exists() && i < 1000 {
        p = carpeta.join(con(&format!("{base} ({i})")));
        i += 1;
    }
    p
}

fn crear_zip(origen: &Path, zip: &Path) -> Result<bool, String> {
    let padre = origen.parent().ok_or("No sé en qué carpeta está.")?;
    let nombre = origen.file_name().ok_or("Nombre raro.")?;
    #[cfg(windows)]
    {
        let mut c = Command::new(sistema32().join("tar.exe"));
        c.arg("-a")
            .arg("-c")
            .arg("-f")
            .arg(zip)
            .arg("-C")
            .arg(padre)
            .arg(nombre);
        correr(c, Duration::from_secs(300))
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("zip");
        c.arg("-q")
            .arg("-r")
            .arg(zip)
            .arg(nombre)
            .current_dir(padre);
        correr(c, Duration::from_secs(300))
            .map_err(|e| format!("{e} (en Linux hace falta el programa «zip»)"))
    }
}

fn extraer_zip(zip: &Path, destino: &Path) -> Result<bool, String> {
    #[cfg(windows)]
    {
        let mut c = Command::new(sistema32().join("tar.exe"));
        c.arg("-x").arg("-f").arg(zip).arg("-C").arg(destino);
        correr(c, Duration::from_secs(300))
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("unzip");
        c.arg("-q").arg("-n").arg(zip).arg("-d").arg(destino);
        correr(c, Duration::from_secs(300))
            .map_err(|e| format!("{e} (en Linux hace falta el programa «unzip»)"))
    }
}

fn mostrar_en_carpeta(ruta: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut c = Command::new(
            sistema32()
                .parent()
                .map_or_else(|| PathBuf::from(r"C:\Windows"), Path::to_path_buf)
                .join("explorer.exe"),
        );
        c.arg(format!("/select,{}", ruta.display()));
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c.spawn().map(drop).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let padre = ruta.parent().ok_or("No sé en qué carpeta está.")?;
        crate::plataforma::abrir_ruta(padre).map_err(|e| e.to_string())
    }
}

/// Lista cerrada de programas para «abrí X con …».
fn programa_para(alias: &str) -> Option<PathBuf> {
    let a = alias.trim();
    #[cfg(windows)]
    {
        let s = sistema32();
        let raiz = s.parent()?.to_path_buf();
        match a {
            "bloc de notas" | "notepad" | "bloc" | "notas" => Some(raiz.join("notepad.exe")),
            "paint" | "mspaint" => Some(s.join("mspaint.exe")),
            "wordpad" => Some(raiz.join(r"Program Files\Windows NT\Accessories\wordpad.exe")),
            _ => None,
        }
        .filter(|p| p.is_file())
    }
    #[cfg(not(windows))]
    {
        let opciones: &[&str] = match a {
            "bloc de notas" | "notepad" | "bloc" | "editor" | "editor de texto" => {
                &["mousepad", "leafpad", "gedit", "geany", "kate"]
            }
            "paint" | "pinta" | "editor de imagenes" => &["pinta", "kolourpaint", "gimp"],
            _ => &[],
        };
        let rutas = std::env::var_os("PATH")?;
        opciones.iter().find_map(|o| {
            std::env::split_paths(&rutas)
                .map(|d| d.join(o))
                .find(|p| p.is_file())
        })
    }
}

#[cfg(windows)]
const CLAVE_RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// ¿Está puesto el arranque con Windows? (Solo Windows.)
fn arranque_activo() -> Result<bool, String> {
    #[cfg(windows)]
    {
        let mut c = Command::new(sistema32().join("reg.exe"));
        c.args(["query", CLAVE_RUN, "/v", "VelinPal"]);
        correr(c, Duration::from_secs(10))
    }
    #[cfg(not(windows))]
    {
        Err("El arranque automático está hecho solo para Windows.".into())
    }
}

fn poner_arranque(activar: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut c = Command::new(sistema32().join("reg.exe"));
        if activar {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let valor = format!("\"{}\" --fondo", exe.display());
            c.args(["add", CLAVE_RUN, "/v", "VelinPal", "/t", "REG_SZ", "/d"])
                .arg(valor)
                .arg("/f");
        } else {
            c.args(["delete", CLAVE_RUN, "/v", "VelinPal", "/f"]);
        }
        match correr(c, Duration::from_secs(10)) {
            Ok(true) => Ok(()),
            Ok(false) => Err("Windows no me dejó cambiarlo.".into()),
            Err(e) => Err(e),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = activar;
        Err("El arranque automático está hecho solo para Windows.".into())
    }
}

// ------------------------------------------------------------------ Comandos

impl<E: BufRead, S: Write> Pal<E, S> {
    fn objeto_de(&mut self, texto: &str) -> io::Result<Option<PathBuf>> {
        self.origen_de(texto)
    }

    pub fn util(&mut self, u: Util) -> io::Result<()> {
        match u {
            Util::RutaAlPortapapeles(obj) => {
                let ruta = match obj {
                    Some(t) => match self.objeto_de(&t)? {
                        Some(p) => p,
                        None => return Ok(()),
                    },
                    None => self
                        .ultimo_objeto
                        .clone()
                        .filter(|p| p.exists())
                        .unwrap_or_else(|| self.cwd.clone()),
                };
                match escribir_portapapeles(&ruta.display().to_string()) {
                    Ok(()) => self.decir(&format!("Copiada al portapapeles: {}", ruta.display())),
                    Err(e) => self.decir(&e),
                }
            }
            Util::TextoAlPortapapeles(t) => {
                if t.chars().count() > 5000 {
                    return self
                        .decir("Es demasiado largo para el portapapeles (máximo 5000 letras).");
                }
                match escribir_portapapeles(&t) {
                    Ok(()) => self.decir("Listo, quedó en el portapapeles."),
                    Err(e) => self.decir(&e),
                }
            }
            Util::VerPortapapeles => match leer_portapapeles() {
                Ok(t) if t.trim().is_empty() => {
                    self.decir("El portapapeles está vacío (o no tiene texto).")
                }
                Ok(t) => {
                    let corto: String = t.chars().take(600).collect();
                    let mas = if t.chars().count() > 600 { "…" } else { "" };
                    self.decir_privado(&format!("Tenés copiado:\n{corto}{mas}"))
                }
                Err(e) => self.decir(&e),
            },
            Util::Comprimir(obj) => self.comprimir(obj),
            Util::Descomprimir(obj) => self.descomprimir(obj),
            Util::MostrarEnCarpeta(t) => {
                let Some(p) = self.objeto_de(&t)? else {
                    return Ok(());
                };
                match mostrar_en_carpeta(&p) {
                    Ok(()) => {
                        crate::hacer::registrar("mostrar", &p.display().to_string(), "ok");
                        self.ultimo_objeto = Some(p.clone());
                        self.decir(&format!(
                            "Listo, te lo muestro en su carpeta: {}",
                            p.display()
                        ))
                    }
                    Err(e) => self.decir(&format!("No pude: {e}")),
                }
            }
            Util::AbrirCon { objeto, programa } => {
                let Some(p) = self.objeto_de(&objeto)? else {
                    return Ok(());
                };
                if !p.is_file() {
                    return self.decir(
                        "Eso no es un archivo; para abrir carpetas decime «abrí <carpeta>».",
                    );
                }
                if crate::es_programa(&p) {
                    return self
                        .decir("No abro programas desde acá; decime el nombre del programa solo.");
                }
                let Some(exe) = programa_para(&programa) else {
                    return self.decir(
                        "Con ese programa no sé abrir. Conozco: bloc de notas, paint (y wordpad en Windows).",
                    );
                };
                let mut c = Command::new(&exe);
                c.arg(&p)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                match c.spawn() {
                    Ok(_) => {
                        crate::hacer::registrar(
                            "abrir con",
                            &format!("{} con {programa}", p.display()),
                            "ok",
                        );
                        self.ultimo_objeto = Some(p);
                        self.decir(&format!("Listo, lo abrí con {programa}."))
                    }
                    Err(e) => self.decir(&format!("No pude abrirlo: {e}")),
                }
            }
            Util::Arranque(accion) => self.arranque(accion),
        }
    }

    fn arranque(&mut self, accion: Option<bool>) -> io::Result<()> {
        if self.necesita_conversacion()? {
            return Ok(());
        }
        let Some(activar) = accion else {
            return match arranque_activo() {
                Ok(a) => self.decir(if a {
                    "Arranco con Windows."
                } else {
                    "No arranco con Windows."
                }),
                Err(e) => self.decir(&e),
            };
        };
        let ya = arranque_activo();
        if let Err(e) = &ya {
            return self.decir(e);
        }
        if ya == Ok(activar) {
            return self.decir(if activar {
                "Ya arranco con Windows."
            } else {
                "Ya estaba sin arrancar con Windows."
            });
        }
        let pregunta = if activar {
            "Voy a agregarme al inicio de Windows (solo tu usuario, sin permisos de administrador) y arrancar oculta, de fondo. ¿Está bien? (s/n) "
        } else {
            "Voy a sacar mi entrada del inicio de Windows (solo esa; no se borra ningún archivo). ¿Está bien? (s/n) "
        };
        if !self.si(pregunta)? {
            return self.decir("Bueno, lo dejo como está.");
        }
        let r = poner_arranque(activar);
        crate::hacer::registrar(
            "arranque",
            if activar { "activar" } else { "desactivar" },
            if r.is_ok() { "ok" } else { "falló" },
        );
        match r {
            Ok(()) if arranque_activo() == Ok(activar) => self.decir(if activar {
                "Listo: desde el próximo inicio arranco oculta. Ctrl+Alt+V me trae."
            } else {
                "Listo, ya no arranco con Windows."
            }),
            Ok(()) => {
                self.decir("Parece que no quedó; revisalo en el Administrador de tareas > Inicio.")
            }
            Err(e) => self.decir(&e),
        }
    }

    fn comprimir(&mut self, obj: Option<String>) -> io::Result<()> {
        if self.necesita_conversacion()? {
            return Ok(());
        }
        let Some(t) = self.pedir(obj, "¿Qué querés comprimir? ")? else {
            return Ok(());
        };
        let Some(origen) = self.objeto_de(&t)? else {
            return Ok(());
        };
        if acciones::es_de_sistema(&origen) {
            return self.decir("No comprimo cosas del sistema.");
        }
        let Some(padre) = origen.parent().map(Path::to_path_buf) else {
            return Ok(());
        };
        if acciones::es_de_sistema(&padre) {
            return self.decir("No creo archivos en carpetas del sistema.");
        }
        let base = origen
            .file_stem()
            .or_else(|| origen.file_name())
            .map_or_else(
                || "archivo".to_string(),
                |s| s.to_string_lossy().into_owned(),
            );
        let zip = nombre_libre(&padre, &base, "zip");
        let peso = if origen.is_file() {
            fs::metadata(&origen).map_or(0, |m| m.len())
        } else {
            0
        };
        let tam = if origen.is_file() {
            format!(" ({})", acciones::humano(peso))
        } else {
            String::new()
        };
        if !self.si(&format!(
            "Comprimo «{}»{tam} en {}? (s/n) ",
            origen.file_name().unwrap_or_default().to_string_lossy(),
            zip.display()
        ))? {
            return self.decir("Bueno, no comprimo nada.");
        }
        self.decir("Comprimiendo… (puede tardar si es grande)")?;
        let r = crear_zip(&origen, &zip);
        let bien = matches!(r, Ok(true)) && fs::metadata(&zip).is_ok_and(|m| m.len() > 0);
        crate::hacer::registrar(
            "comprimir",
            &format!("{} -> {}", origen.display(), zip.display()),
            if bien { "ok" } else { "falló" },
        );
        if bien {
            let t = fs::metadata(&zip).map_or(0, |m| m.len());
            self.ultimo_objeto = Some(zip.clone());
            self.decir(&format!(
                "Listo: {} ({})",
                zip.display(),
                acciones::humano(t)
            ))
        } else {
            let e = r.err().unwrap_or_default();
            self.decir(&format!(
                "No pude comprimirlo. {e} Si quedó un zip incompleto en {}, borralo a mano (yo no borro).",
                padre.display()
            ))
        }
    }

    fn descomprimir(&mut self, obj: Option<String>) -> io::Result<()> {
        if self.necesita_conversacion()? {
            return Ok(());
        }
        let Some(t) = self.pedir(obj, "¿Qué zip descomprimo? ")? else {
            return Ok(());
        };
        let Some(zip) = self.objeto_de(&t)? else {
            return Ok(());
        };
        let es_zip = zip
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !zip.is_file() || !es_zip {
            return self.decir("Por ahora descomprimo solo archivos .zip.");
        }
        let Some(padre) = zip.parent().map(Path::to_path_buf) else {
            return Ok(());
        };
        if acciones::es_de_sistema(&padre) {
            return self.decir("No extraigo cosas en carpetas del sistema.");
        }
        let base = zip.file_stem().map_or_else(
            || "extraido".to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
        let destino = nombre_libre(&padre, &base, "");
        if !self.si(&format!(
            "Extraigo «{}» en una carpeta nueva: {}? (s/n) ",
            zip.file_name().unwrap_or_default().to_string_lossy(),
            destino.display()
        ))? {
            return self.decir("Bueno, no extraigo nada.");
        }
        if let Err(e) = fs::create_dir(&destino) {
            return self.decir(&format!("No pude crear la carpeta: {e}"));
        }
        self.decir("Extrayendo…")?;
        let r = extraer_zip(&zip, &destino);
        let cuantos = fs::read_dir(&destino).map_or(0, |d| d.count());
        let bien = matches!(r, Ok(true)) && cuantos > 0;
        crate::hacer::registrar(
            "descomprimir",
            &format!("{} -> {}", zip.display(), destino.display()),
            if bien { "ok" } else { "falló" },
        );
        if bien {
            self.ultimo_objeto = Some(destino.clone());
            self.cwd_sugerido(&destino)?;
            self.decir(&format!(
                "Listo: {} ({cuantos} elementos arriba de todo)",
                destino.display()
            ))
        } else {
            self.decir(&format!(
                "No pude extraerlo del todo. {} La carpeta {} quedó como estaba; borrala a mano si no la querés.",
                r.err().unwrap_or_default(),
                destino.display()
            ))
        }
    }

    fn cwd_sugerido(&mut self, _d: &Path) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn u(t: &str) -> Option<Util> {
        let t = crate::expandir(t);
        interpretar(&t, &normalizar(&t))
    }
    fn s(x: &str) -> Option<String> {
        Some(x.to_string())
    }

    #[test]
    fn entiende_portapapeles() {
        assert_eq!(u("copiá la ruta"), Some(Util::RutaAlPortapapeles(None)));
        assert_eq!(
            u("copiá la ruta de esta carpeta"),
            Some(Util::RutaAlPortapapeles(None))
        );
        assert_eq!(
            u("copiame la ruta de informe.pdf"),
            Some(Util::RutaAlPortapapeles(s("informe.pdf")))
        );
        assert_eq!(
            u("qué tengo en el portapapeles"),
            Some(Util::VerPortapapeles)
        );
        assert_eq!(u("qué tengo copiado"), Some(Util::VerPortapapeles));
        assert_eq!(
            u("copiá al portapapeles hola che"),
            Some(Util::TextoAlPortapapeles("hola che".into()))
        );
        assert_eq!(
            u("poné hola che en el portapapeles"),
            Some(Util::TextoAlPortapapeles("hola che".into()))
        );
        assert_eq!(u("copiá foto.jpg a Fotos"), None);
    }

    #[test]
    fn entiende_zip() {
        assert_eq!(u("comprimí fotos"), Some(Util::Comprimir(s("fotos"))));
        assert_eq!(
            u("hacé un zip de la carpeta Fotos"),
            Some(Util::Comprimir(s("Fotos")))
        );
        assert_eq!(
            u("descomprimí mods.zip"),
            Some(Util::Descomprimir(s("mods.zip")))
        );
        assert_eq!(
            u("extraé el zip mods.zip"),
            Some(Util::Descomprimir(s("mods.zip")))
        );
    }

    #[test]
    fn entiende_mostrar_y_abrir_con() {
        assert_eq!(
            u("abrí la carpeta donde está informe.pdf"),
            Some(Util::MostrarEnCarpeta("informe.pdf".into()))
        );
        assert_eq!(
            u("mostrame informe.pdf en el explorador"),
            Some(Util::MostrarEnCarpeta("informe.pdf".into()))
        );
        assert_eq!(u("abrí la carpeta de descargas"), None);
        assert_eq!(
            u("abrí notas.txt con el bloc de notas"),
            Some(Util::AbrirCon {
                objeto: "notas.txt".into(),
                programa: "bloc de notas".into()
            })
        );
        assert_eq!(u("abrí paint"), None);
    }

    #[test]
    fn entiende_arranque() {
        assert_eq!(u("iniciá con windows"), Some(Util::Arranque(Some(true))));
        assert_eq!(
            u("que arranques con windows"),
            Some(Util::Arranque(Some(true)))
        );
        assert_eq!(
            u("no arranques con windows"),
            Some(Util::Arranque(Some(false)))
        );
        assert_eq!(
            u("sacate del inicio de windows"),
            Some(Util::Arranque(Some(false)))
        );
    }

    #[test]
    fn nombres_libres() {
        let d = std::env::temp_dir().join(format!("vp-libre-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        assert_eq!(nombre_libre(&d, "x", "zip"), d.join("x.zip"));
        fs::write(d.join("x.zip"), "1").unwrap();
        assert_eq!(nombre_libre(&d, "x", "zip"), d.join("x (2).zip"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn zip_de_ida_y_vuelta() {
        let hay = |p: &str| {
            Command::new(p).arg("-v").output().is_ok() || Command::new(p).output().is_ok()
        };
        if !(hay("zip") && hay("unzip")) {
            return;
        }
        let d = std::env::temp_dir().join(format!("vp-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("datos")).unwrap();
        fs::write(d.join("datos/a.txt"), "hola").unwrap();
        let zip = d.join("datos.zip");
        assert_eq!(crear_zip(&d.join("datos"), &zip), Ok(true));
        let fuera = d.join("fuera");
        fs::create_dir(&fuera).unwrap();
        assert_eq!(extraer_zip(&zip, &fuera), Ok(true));
        assert_eq!(
            fs::read_to_string(fuera.join("datos/a.txt")).unwrap(),
            "hola"
        );
        let _ = fs::remove_dir_all(&d);
    }
}
