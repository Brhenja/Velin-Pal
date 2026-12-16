//! Acciones sobre la computadora: ir a carpetas, listar, medir tamaños, crear
//! carpetas y archivos nuevos, abrir lo que hay en la carpeta actual y correr un
//! puñado de comandos de lectura.
//!
//! Criterio de seguridad (el mismo del resto del programa):
//! - Todo sale de una lista cerrada; el texto del usuario nunca se ejecuta como comando.
//!   Los comandos son fijos y solo aceptan un parámetro validado (el destino de un ping).
//! - Crear nunca pisa nada (`create_new`), nunca toca carpetas del sistema y siempre
//!   se confirma antes.
//! - Nada se borra ni se sobrescribe.
//! - Cada creación y cada comando quedan en `registro.log`.

use crate::orden::{normalizar, Carpeta};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destino {
    Arriba,
    Carpeta(Carpeta),
    Nombre(String),
    Ruta(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    Ip,
    Disco,
    Memoria,
    Procesos,
    Ping(String),
    Sistema,
    Usuario,
    Hostname,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accion {
    Ir(Destino),
    Donde,
    /// `None`: la carpeta actual.
    Listar(Option<Destino>),
    Pesar(Option<Destino>),
    CrearCarpeta(String),
    CrearArchivo {
        nombre: String,
        texto: Option<String>,
    },
    /// «abrí notas.txt»: solo vale si hay algo con ese nombre en la carpeta actual.
    AbrirEntrada(String),
    Comando(Cmd),
    /// «ejecutá …» con algo que no está en la lista.
    ComandoDesconocido,
}

const RELLENO: &[&str] = &[
    "a",
    "al",
    "la",
    "el",
    "los",
    "las",
    "de",
    "del",
    "mi",
    "mis",
    "tu",
    "carpeta",
    "directorio",
    "hacia",
    "en",
    "un",
    "una",
    "me",
    "te",
];

pub fn destino(original: &[&str], normales: &[&str]) -> Option<Destino> {
    let mut o = Vec::new();
    let mut n = Vec::new();
    for (a, b) in original.iter().zip(normales) {
        if o.is_empty() && RELLENO.contains(b) {
            continue;
        }
        o.push(*a);
        n.push(*b);
    }
    // «de mi carpeta personal»: «carpeta» ya se sacó, queda «personal».
    if n.is_empty() {
        return None;
    }
    let texto = n.join(" ");
    // «desca» → Descargas: un comienzo de al menos 4 letras del nombre de una carpeta conocida.
    let texto = if texto.chars().count() >= 4 && !texto.contains(' ') {
        [
            "descargas",
            "escritorio",
            "documentos",
            "imagenes",
            "musica",
            "videos",
        ]
        .iter()
        .find(|c| c.starts_with(texto.as_str()))
        .map_or(texto, |c| (*c).to_string())
    } else {
        texto
    };
    let carpeta = match texto.as_str() {
        "personal" | "casa" | "home" | "inicio" | "carpeta personal" => Some(Carpeta::Personal),
        "escritorio" | "desktop" => Some(Carpeta::Escritorio),
        "descargas" | "downloads" => Some(Carpeta::Descargas),
        "documentos" | "documents" => Some(Carpeta::Documentos),
        "imagenes" | "pictures" => Some(Carpeta::Imagenes),
        "musica" | "music" => Some(Carpeta::Musica),
        "videos" => Some(Carpeta::Videos),
        _ => None,
    };
    if let Some(c) = carpeta {
        return Some(Destino::Carpeta(c));
    }
    let crudo = o.join(" ");
    if matches!(
        texto.as_str(),
        "arriba" | "atras" | "anterior" | "padre" | ".."
    ) {
        return Some(Destino::Arriba);
    }
    if crudo.contains(':') || crudo.starts_with(['/', '\\', '~']) || crudo.starts_with("..") {
        return Some(Destino::Ruta(crudo));
    }
    Some(Destino::Nombre(crudo))
}

/// Nombre válido para algo nuevo: sin separadores, sin «..», sin caracteres raros.
pub fn nombre_valido(n: &str) -> bool {
    let n = n.trim();
    if n.is_empty()
        || n.chars().count() > 100
        || n.starts_with('.')
        || n.ends_with('.')
        || n.ends_with(' ')
    {
        return false;
    }
    if !n
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-' | '(' | ')'))
    {
        return false;
    }
    let base = n.split('.').next().unwrap_or("").to_lowercase();
    !matches!(
        base.as_str(),
        "con" | "prn" | "aux" | "nul" | "com1" | "com2" | "com3" | "lpt1" | "lpt2" | "lpt3"
    )
}

/// Interpreta la frase; `original` conserva mayúsculas (para nombres y textos).
pub fn interpretar(original: &str, normal: &str) -> Option<Accion> {
    let o: Vec<&str> = original.split_whitespace().collect();
    let limpio = normal.replace(['¿', '?', '!', '¡'], "");
    let n: Vec<&str> = limpio.split_whitespace().collect();
    if o.len() != n.len() || n.is_empty() {
        return None;
    }
    let t = n.join(" ");
    let t = t.as_str();

    // Dónde estoy
    if matches!(
        t,
        "donde estoy"
            | "en que carpeta estoy"
            | "en donde estoy"
            | "ruta actual"
            | "pwd"
            | "directorio actual"
            | "carpeta actual"
            | "en que directorio estoy"
            | "cual es la carpeta actual"
    ) {
        return Some(Accion::Donde);
    }
    // Subir
    if matches!(
        t,
        "subi"
            | "subi un nivel"
            | "subir"
            | "volve"
            | "volve atras"
            | "atras"
            | "carpeta anterior"
            | "cd .."
            | "subi una carpeta"
            | "anda atras"
            | "anda arriba"
            | "subime"
    ) {
        return Some(Accion::Ir(Destino::Arriba));
    }
    // Ir a…
    if matches!(
        n[0],
        "anda"
            | "andate"
            | "ir"
            | "ve"
            | "vamos"
            | "entra"
            | "entrar"
            | "cd"
            | "movete"
            | "cambia"
            | "cambiate"
            | "metete"
            | "llevame"
            | "ingresa"
            | "ingresar"
            | "mudate"
            | "posicionate"
            | "salta"
    ) && n.len() > 1
    {
        let resto = if n[0] == "cambia" || n[0] == "cambiate" {
            // «cambiá a la carpeta X»
            &n[1..]
        } else {
            &n[1..]
        };
        if let Some(d) = destino(&o[1..], resto) {
            return Some(Accion::Ir(d));
        }
    }
    // Listar
    let verbos_lista = [
        "lista", "listame", "listar", "ls", "dir", "mostrame", "mostra", "ver",
    ];
    let pide_lista = t.starts_with("que hay")
        || t.starts_with("que archivos")
        || t.starts_with("que tengo")
        || t.starts_with("que contiene")
        || t == "contenido"
        || verbos_lista.contains(&n[0])
            && (n.len() == 1
                || n.iter().any(|w| {
                    ["archivos", "carpetas", "contenido", "todo", "aca", "esto"].contains(w)
                }));
    if pide_lista {
        let ceros = [
            "que",
            "hay",
            "archivos",
            "tengo",
            "contiene",
            "carpetas",
            "contenido",
            "lista",
            "listame",
            "listar",
            "ls",
            "dir",
            "mostrame",
            "mostra",
            "ver",
            "todos",
            "todo",
            "los",
            "las",
            "aca",
            "esto",
            "esta",
            "ahi",
            "alli",
            "en",
            "de",
            "la",
            "el",
        ];
        let idx: Vec<usize> = (0..n.len()).filter(|i| !ceros.contains(&n[*i])).collect();
        if idx.is_empty() {
            return Some(Accion::Listar(None));
        }
        // «qué hay en descargas»
        let pos = n
            .iter()
            .position(|w| *w == "en" || *w == "de")
            .map_or(0, |p| p + 1);
        if pos < n.len() {
            if let Some(d) = destino(&o[pos..], &n[pos..]) {
                return Some(Accion::Listar(Some(d)));
            }
        }
        return Some(Accion::Listar(None));
    }
    // Cuánto pesa
    let pesa = n.iter().position(|w| {
        matches!(
            *w,
            "pesa" | "pesan" | "ocupa" | "ocupan" | "tamano" | "tamaño" | "peso"
        )
    });
    if let Some(i) = pesa {
        let resto = &n[i + 1..];
        let propio = ["esta", "esto", "todo", "aca", "ahi", "actual"];
        let hay_nombre = resto
            .iter()
            .any(|w| !propio.contains(w) && !RELLENO.contains(w));
        if !hay_nombre {
            return Some(Accion::Pesar(None));
        }
        if let Some(d) = destino(&o[i + 1..], resto) {
            return Some(Accion::Pesar(Some(d)));
        }
        return Some(Accion::Pesar(None));
    }
    // Crear
    if matches!(
        n[0],
        "crea" | "crear" | "creame" | "hace" | "haceme" | "nueva" | "nuevo" | "genera" | "generame"
    ) {
        let mut k = n.iter().position(|w| {
            matches!(
                *w,
                "carpeta" | "directorio" | "archivo" | "documento" | "txt"
            )
        });
        // «crea asd.txt con el texto hola»: sin decir «archivo», pero con extensión.
        if k.is_none() {
            k = (1..o.len())
                .find(|&i| {
                    o[i].rsplit_once('.').is_some_and(|(b, e)| {
                        !b.is_empty()
                            && (1..=5).contains(&e.len())
                            && e.chars().all(|c| c.is_ascii_alphanumeric())
                    })
                })
                .map(|i| i - 1);
        }
        if let Some(k) = k {
            let es_carpeta = matches!(n[k], "carpeta" | "directorio");
            let mut ini = k + 1;
            while ini < n.len()
                && matches!(
                    n[ini],
                    "llamada"
                        | "llamado"
                        | "que"
                        | "se"
                        | "llame"
                        | "de"
                        | "nombre"
                        | "con"
                        | "el"
                        | "la"
                        | "un"
                        | "una"
                        | "para"
                        | "las"
                        | "los"
                )
                && (es_carpeta || n[ini] != "con")
            {
                ini += 1;
            }
            // El nombre llega hasta «con el texto» / «que diga».
            let fin = (ini..n.len())
                .find(|&i| n[i] == "con" || (n[i] == "que" && n.get(i + 1) == Some(&"diga")))
                .unwrap_or(n.len());
            if ini >= fin {
                return None;
            }
            let mut nombre = o[ini..fin].join(" ");
            if es_carpeta {
                return Some(Accion::CrearCarpeta(nombre));
            }
            if !nombre.contains('.') {
                nombre.push_str(".txt");
            }
            let texto = if fin < n.len() {
                let mut c = fin + 1;
                while c < n.len()
                    && matches!(
                        n[c],
                        "el" | "texto" | "contenido" | "diga" | "que" | "la" | "frase"
                    )
                {
                    c += 1;
                }
                let x = o[c.min(o.len())..].join(" ");
                (!x.is_empty()).then_some(x)
            } else {
                None
            };
            return Some(Accion::CrearArchivo { nombre, texto });
        }
    }
    // Abrir algo de la carpeta actual
    if matches!(n[0], "abri" | "abrir" | "abrime" | "abre") && n.len() > 1 {
        let resto: Vec<&str> = o[1..].to_vec();
        let sin: Vec<&str> = resto
            .iter()
            .copied()
            .skip_while(|w| {
                ["el", "la", "los", "las", "archivo", "carpeta"].contains(&normalizar(w).as_str())
            })
            .collect();
        if !sin.is_empty() {
            return Some(Accion::AbrirEntrada(sin.join(" ")));
        }
    }
    // Comandos
    comando(&n, &o, t)
}

fn host_valido(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && !h.starts_with('-')
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn comando(n: &[&str], o: &[&str], t: &str) -> Option<Accion> {
    // «ping a google.com»
    if n[0] == "ping"
        || (n.len() > 1 && n[0] == "hace" && n[1] == "ping")
        || t.starts_with("hacer ping")
    {
        let host = o.last()?;
        if n.len() >= 2 && host_valido(host) && *host != "ping" {
            return Some(Accion::Comando(Cmd::Ping((*host).to_string())));
        }
        return None;
    }
    let pide = |xs: &[&str]| xs.contains(&t);
    let tiene = |xs: &[&str]| n.iter().any(|w| xs.contains(w));
    if n.len() <= 8 {
        if tiene(&["nombre", "llama"])
            && tiene(&[
                "pc",
                "compu",
                "computadora",
                "equipo",
                "maquina",
                "hostname",
            ])
        {
            return Some(Accion::Comando(Cmd::Hostname));
        }
        if tiene(&["ram", "memoria"])
            && tiene(&["libre", "queda", "tengo", "disponible", "hay", "uso", "uso"])
            && !tiene(&["borrar", "liberar"])
        {
            return Some(Accion::Comando(Cmd::Memoria));
        }
        if tiene(&["disco", "espacio", "almacenamiento"])
            && tiene(&[
                "libre",
                "queda",
                "tengo",
                "disponible",
                "hay",
                "disco",
                "ocupado",
            ])
            && !tiene(&["carpeta", "archivo"])
        {
            return Some(Accion::Comando(Cmd::Disco));
        }
        if tiene(&["procesos", "tareas"]) && !tiene(&["matar", "cerrar", "terminar"]) {
            return Some(Accion::Comando(Cmd::Procesos));
        }
        if tiene(&["ip"]) && !tiene(&["ping"]) {
            return Some(Accion::Comando(Cmd::Ip));
        }
    }
    if pide(&[
        "mi ip",
        "ip",
        "cual es mi ip",
        "direccion ip",
        "mi direccion ip",
        "que ip tengo",
        "ipconfig",
    ]) {
        return Some(Accion::Comando(Cmd::Ip));
    }
    if pide(&[
        "espacio libre",
        "espacio en disco",
        "cuanto espacio libre hay",
        "cuanto espacio me queda",
        "discos",
        "cuanto espacio hay",
        "espacio del disco",
        "cuanto espacio tengo",
    ]) {
        return Some(Accion::Comando(Cmd::Disco));
    }
    if pide(&[
        "ram libre",
        "memoria libre",
        "cuanta ram libre",
        "cuanta ram tengo",
        "memoria del sistema",
        "cuanta memoria libre",
    ]) {
        return Some(Accion::Comando(Cmd::Memoria));
    }
    if pide(&[
        "procesos",
        "que esta corriendo",
        "programas corriendo",
        "que programas estan corriendo",
        "lista de procesos",
    ]) {
        return Some(Accion::Comando(Cmd::Procesos));
    }
    if pide(&[
        "version del sistema",
        "que sistema tengo",
        "version de windows",
        "version del so",
        "que sistema operativo tengo",
    ]) {
        return Some(Accion::Comando(Cmd::Sistema));
    }
    if pide(&[
        "quien soy",
        "mi usuario",
        "usuario",
        "con que usuario estoy",
        "whoami",
    ]) {
        return Some(Accion::Comando(Cmd::Usuario));
    }
    if matches!(
        n[0],
        "ejecuta" | "ejecutame" | "corre" | "correme" | "lanza" | "comando"
    ) {
        return Some(Accion::ComandoDesconocido);
    }
    None
}

/// Programa y argumentos fijos de un comando, para este sistema.
pub fn linea(c: &Cmd) -> (String, Vec<String>) {
    let s = |x: &str| x.to_string();
    let v = |xs: &[&str]| xs.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    if cfg!(windows) {
        match c {
            Cmd::Ip => (s("ipconfig"), vec![]),
            Cmd::Disco => (
                s("wmic"),
                v(&["logicaldisk", "get", "caption,freespace,size"]),
            ),
            Cmd::Memoria => (
                s("wmic"),
                v(&["OS", "get", "FreePhysicalMemory,TotalVisibleMemorySize"]),
            ),
            Cmd::Procesos => (s("tasklist"), vec![]),
            Cmd::Ping(h) => (s("ping"), vec![s("-n"), s("2"), h.clone()]),
            Cmd::Sistema => (s("cmd"), v(&["/C", "ver"])),
            Cmd::Usuario => (s("whoami"), vec![]),
            Cmd::Hostname => (s("hostname"), vec![]),
        }
    } else {
        match c {
            Cmd::Ip => (s("hostname"), v(&["-I"])),
            Cmd::Disco => (s("df"), v(&["-h"])),
            Cmd::Memoria => (s("free"), v(&["-h"])),
            Cmd::Procesos => (s("ps"), v(&["-eo", "pid,pcpu,pmem,comm", "--sort=-pmem"])),
            Cmd::Ping(h) => (s("ping"), vec![s("-c"), s("2"), s("-W"), s("2"), h.clone()]),
            Cmd::Sistema => (s("uname"), v(&["-a"])),
            Cmd::Usuario => (s("whoami"), vec![]),
            Cmd::Hostname => (s("hostname"), vec![]),
        }
    }
}

/// Otra forma fija de pedir lo mismo, para cuando falta el programa principal (solo Windows).
fn alternativa(c: &Cmd) -> Option<(String, Vec<String>)> {
    if !cfg!(windows) {
        return None;
    }
    let script = match c {
        Cmd::Disco => {
            "Write-Output 'Caption FreeSpace Size'; \
             Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | \
             ForEach-Object { '{0} {1} {2}' -f $_.DeviceID,$_.FreeSpace,$_.Size }"
        }
        Cmd::Memoria => {
            "Write-Output 'FreePhysicalMemory TotalVisibleMemorySize'; \
             $o = Get-CimInstance Win32_OperatingSystem; \
             '{0} {1}' -f $o.FreePhysicalMemory,$o.TotalVisibleMemorySize"
        }
        _ => return None,
    };
    Some((
        "powershell".into(),
        ["-NoProfile", "-NonInteractive", "-Command", script]
            .iter()
            .map(|x| (*x).to_string())
            .collect(),
    ))
}

/// Corre un comando fijo (sin shell) con un tope de tiempo. Devuelve la salida y si terminó bien.
pub fn correr(c: &Cmd, tope: Duration) -> Result<(String, bool), String> {
    let (prog, args) = linea(c);
    let lanzar = |p: &str, a: &[String]| {
        Command::new(p)
            .args(a)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
    };
    let mut hijo = match lanzar(&prog, &args) {
        Ok(h) => h,
        // En Windows nuevos `wmic` ya no existe: se prueba con PowerShell (comando fijo).
        Err(e) => match alternativa(c) {
            Some((p, a)) => lanzar(&p, &a).map_err(|e| format!("no pude ejecutar {p}: {e}"))?,
            None => return Err(format!("no pude ejecutar {prog}: {e}")),
        },
    };
    let inicio = Instant::now();
    let estado = loop {
        match hijo.try_wait() {
            Ok(Some(e)) => break e,
            Ok(None) if inicio.elapsed() > tope => {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err(format!(
                    "{prog} tardó más de {} s y lo corté",
                    tope.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let mut salida = String::new();
    if let Some(mut p) = hijo.stdout.take() {
        let mut b = Vec::new();
        let _ = p.by_ref().take(200_000).read_to_end(&mut b);
        salida.push_str(&crate::plataforma::decodificar_consola(&b));
    }
    if salida.trim().is_empty() {
        if let Some(mut p) = hijo.stderr.take() {
            let mut b = Vec::new();
            let _ = p.by_ref().take(20_000).read_to_end(&mut b);
            salida.push_str(&crate::plataforma::decodificar_consola(&b));
        }
    }
    Ok((salida, estado.success()))
}

/// Formatea en claro la salida cruda de wmic (Windows): bytes y KB se leen mal.
pub fn resumir(c: &Cmd, salida: &str) -> Option<String> {
    let gb = |x: f64| format!("{:.1}", x / 1e9).replace('.', ",");
    match c {
        Cmd::Disco if salida.contains("FreeSpace") => {
            let mut r = Vec::new();
            for l in salida.lines().skip(1) {
                let p: Vec<&str> = l.split_whitespace().collect();
                if let [u, libre, total] = p[..] {
                    if let (Ok(l), Ok(t)) = (libre.parse::<f64>(), total.parse::<f64>()) {
                        r.push(format!("{u} {} GB libres de {} GB", gb(l), gb(t)));
                    }
                }
            }
            (!r.is_empty()).then(|| r.join("\n"))
        }
        Cmd::Memoria if salida.contains("FreePhysicalMemory") => {
            let p: Vec<f64> = salida
                .lines()
                .nth(1)?
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            let [libre, total] = p[..] else { return None };
            Some(format!(
                "Memoria libre: {} GB de {} GB",
                gb(libre * 1024.0),
                gb(total * 1024.0)
            ))
        }
        _ => None,
    }
}

/// Carpetas donde no se crea nada (ni se pisa): las del sistema.
pub fn es_de_sistema(ruta: &Path) -> bool {
    let s = ruta.to_string_lossy().to_lowercase().replace('\\', "/");
    let prefijos = [
        "c:/windows",
        "c:/program files",
        "c:/programdata",
        "c:/system volume information",
        "c:/$recycle.bin",
        "/etc",
        "/bin",
        "/sbin",
        "/usr",
        "/boot",
        "/sys",
        "/proc",
        "/dev",
        "/lib",
        "/lib64",
        "/var",
        "/run",
        "/opt",
        "/root",
        "/snap",
    ];
    prefijos
        .iter()
        .any(|p| s == *p || s.starts_with(&format!("{p}/")))
        || s == "/"
        || (s.len() <= 3 && s.ends_with(":/") || s.len() == 2 && s.ends_with(':'))
}

pub fn humano(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", U[i]).replace('.', ",")
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Medida {
    pub bytes: u64,
    pub archivos: u64,
    pub carpetas: u64,
    /// Se cortó por tiempo o por cantidad: el total es un mínimo.
    pub incompleta: bool,
}

/// Tamaño de un archivo o de una carpeta (suma recursiva, sin seguir enlaces).
pub fn medir(ruta: &Path, tope: Duration) -> Medida {
    let mut m = Medida::default();
    let inicio = Instant::now();
    let Ok(meta) = fs::symlink_metadata(ruta) else {
        return m;
    };
    if !meta.is_dir() {
        m.bytes = meta.len();
        m.archivos = 1;
        return m;
    }
    let mut pila = vec![ruta.to_path_buf()];
    let mut vistos = 0u64;
    while let Some(c) = pila.pop() {
        let Ok(rd) = fs::read_dir(&c) else { continue };
        for e in rd.flatten() {
            vistos += 1;
            if vistos > 1_000_000 || (vistos.is_multiple_of(256) && inicio.elapsed() > tope) {
                m.incompleta = true;
                return m;
            }
            let Ok(meta) = fs::symlink_metadata(e.path()) else {
                continue;
            };
            if meta.is_dir() {
                m.carpetas += 1;
                pila.push(e.path());
            } else if meta.is_file() {
                m.archivos += 1;
                m.bytes += meta.len();
            }
        }
    }
    m
}

/// Lo que hay en una carpeta que se llama como `nombre` (sin importar tildes ni mayúsculas).
/// Oculta o del sistema: en Windows por atributos, en Linux por empezar con punto.
fn oculta(e: &fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = e.metadata() {
            // FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM
            return m.file_attributes() & 0x6 != 0;
        }
    }
    e.file_name().to_string_lossy().starts_with('.')
}

/// Cantidad mínima de cambios de letras para pasar de un texto a otro.
pub fn distancia(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut fila: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut anterior = fila[0];
        fila[0] = i;
        for j in 1..=b.len() {
            let tmp = fila[j];
            fila[j] = (fila[j] + 1)
                .min(fila[j - 1] + 1)
                .min(anterior + usize::from(a[i - 1] != b[j - 1]));
            anterior = tmp;
        }
    }
    fila[b.len()]
}

/// El nombre más parecido (tipeo de una o dos letras) de entre `candidatos`, si es único.
pub fn parecido<'a>(buscado: &str, candidatos: &'a [String]) -> Option<&'a String> {
    let buscado = normalizar(buscado);
    if buscado.chars().count() < 4 {
        return None;
    }
    let tope = if buscado.chars().count() >= 7 { 2 } else { 1 };
    let mut puntuados: Vec<(usize, &String)> = candidatos
        .iter()
        .map(|c| (distancia(&buscado, &normalizar(c)), c))
        .filter(|(d, _)| *d > 0 && *d <= tope)
        .collect();
    puntuados.sort_by_key(|p| p.0);
    match puntuados.as_slice() {
        [(_, c)] => Some(c),
        [(d1, c), (d2, _), ..] if d1 < d2 => Some(c),
        _ => None,
    }
}

pub fn entradas_como(carpeta: &Path, nombre: &str, solo_carpetas: bool) -> Vec<PathBuf> {
    let buscado = normalizar(nombre);
    let Ok(rd) = fs::read_dir(carpeta) else {
        return vec![];
    };
    let con_punto = buscado.starts_with('.');
    let todas: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| con_punto || !oculta(e))
        .map(|e| e.path())
        .filter(|p| !solo_carpetas || p.is_dir())
        .collect();
    let nom = |p: &PathBuf| {
        normalizar(
            &p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )
    };
    let exactas: Vec<PathBuf> = todas
        .iter()
        .filter(|p| nom(p) == buscado)
        .cloned()
        .collect();
    if !exactas.is_empty() {
        return exactas;
    }
    // Sin la extensión: «notas» encuentra «notas.txt».
    let sin_ext: Vec<PathBuf> = todas
        .iter()
        .filter(|p| {
            p.file_stem()
                .is_some_and(|s| normalizar(&s.to_string_lossy()) == buscado)
        })
        .cloned()
        .collect();
    if !sin_ext.is_empty() {
        return sin_ext;
    }
    // Los que empiezan igual van primero: «d» → Desktop, Documents, Downloads.
    let mut empiezan: Vec<PathBuf> = todas
        .iter()
        .filter(|p| !buscado.is_empty() && nom(p).starts_with(&buscado))
        .cloned()
        .collect();
    if !empiezan.is_empty() {
        empiezan.sort();
        return empiezan;
    }
    let palabras: Vec<&str> = buscado.split_whitespace().collect();
    let mut parecidas: Vec<PathBuf> = todas
        .iter()
        .filter(|p| {
            let x = nom(p);
            !palabras.is_empty() && palabras.iter().all(|w| x.contains(w))
        })
        .cloned()
        .collect();
    parecidas.sort();
    parecidas
}

/// Palabras de pedido que no son parte del nombre («quiero ir a la carpeta fotos» → «fotos»).
const PARA_NOMBRE: &[&str] = &[
    "entrar",
    "entra",
    "saber",
    "cambiar",
    "cambia",
    "mostrar",
    "quiero",
    "quisiera",
    "necesito",
    "necesitaria",
    "gustaria",
    "podes",
    "puedes",
    "podrias",
    "me",
    "te",
    "mostrame",
    "ver",
    "ir",
    "anda",
    "andate",
    "carpeta",
    "directorio",
    "archivo",
    "cuanto",
    "pesa",
    "ocupa",
    "hay",
    "en",
    "de",
    "del",
    "el",
    "la",
    "los",
    "las",
    "un",
    "una",
    "por",
    "favor",
    "que",
    "crear",
    "crea",
    "creame",
    "hacer",
    "hace",
    "haceme",
    "abrir",
    "abri",
    "abrime",
    "buscar",
    "busca",
    "buscame",
    "ordenar",
    "ordena",
    "ordename",
    "llamada",
    "llamado",
    "llamar",
    "nombre",
    "con",
    "mi",
    "mis",
    "a",
    "al",
    "y",
    "para",
    "lo",
    "le",
    "tengo",
    "dentro",
    "listar",
    "lista",
    "listame",
    "decime",
    "dime",
    "tamano",
    "tamaño",
    "peso",
    "todo",
    "esto",
    "aca",
    "alli",
    "ahi",
    "quien",
    "donde",
    "como",
    "cual",
    "cuales",
    "metete",
    "llevame",
    "ingresar",
    "ingresa",
    "entrame",
    "nueva",
    "nuevo",
    "arreglar",
    "arregla",
    "acomodar",
    "acomoda",
    "organizar",
    "organiza",
    "desordenado",
    "desordenada",
    "esta",
    "estan",
    "es",
    "se",
    "llame",
    "llama",
    "ponele",
    "poner",
    "pone",
];

/// Lo que queda de la frase sin las palabras de pedido (hasta 4 palabras, con mayúsculas).
pub fn nombre_en(texto: &str) -> String {
    let limpio = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    texto
        .split_whitespace()
        .map(limpio)
        .filter(|w| !w.is_empty() && !PARA_NOMBRE.contains(&normalizar(w).as_str()))
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn a(t: &str) -> Option<Accion> {
        interpretar(t, &normalizar(t))
    }

    #[test]
    fn entiende_navegacion() {
        assert_eq!(
            a("andá a descargas"),
            Some(Accion::Ir(Destino::Carpeta(Carpeta::Descargas)))
        );
        assert_eq!(
            a("ir al escritorio"),
            Some(Accion::Ir(Destino::Carpeta(Carpeta::Escritorio)))
        );
        assert_eq!(
            a("entrá a la carpeta Fotos Viejas"),
            Some(Accion::Ir(Destino::Nombre("Fotos Viejas".into())))
        );
        assert_eq!(a("subí un nivel"), Some(Accion::Ir(Destino::Arriba)));
        assert_eq!(a("cd .."), Some(Accion::Ir(Destino::Arriba)));
        assert_eq!(
            a("andá a C:\\Users\\Pepe"),
            Some(Accion::Ir(Destino::Ruta("C:\\Users\\Pepe".into())))
        );
        assert_eq!(a("dónde estoy?"), Some(Accion::Donde));
    }

    #[test]
    fn entiende_listar_y_pesar() {
        assert_eq!(a("qué hay acá"), Some(Accion::Listar(None)));
        assert_eq!(a("listame los archivos"), Some(Accion::Listar(None)));
        assert_eq!(
            a("qué hay en descargas"),
            Some(Accion::Listar(Some(Destino::Carpeta(Carpeta::Descargas))))
        );
        assert_eq!(a("cuánto pesa esta carpeta"), Some(Accion::Pesar(None)));
        assert_eq!(
            a("cuánto pesa descargas"),
            Some(Accion::Pesar(Some(Destino::Carpeta(Carpeta::Descargas))))
        );
        assert_eq!(
            a("cuánto pesa informe.pdf"),
            Some(Accion::Pesar(Some(Destino::Nombre("informe.pdf".into()))))
        );
        assert_eq!(a("cuánto ocupa"), Some(Accion::Pesar(None)));
    }

    #[test]
    fn entiende_crear() {
        assert_eq!(
            a("creá una carpeta Fotos"),
            Some(Accion::CrearCarpeta("Fotos".into()))
        );
        assert_eq!(
            a("crear carpeta llamada Mis Cosas"),
            Some(Accion::CrearCarpeta("Mis Cosas".into()))
        );
        assert_eq!(
            a("creá un archivo notas.txt"),
            Some(Accion::CrearArchivo {
                nombre: "notas.txt".into(),
                texto: None
            })
        );
        assert_eq!(
            a("creá un archivo Lista con el texto leche y pan"),
            Some(Accion::CrearArchivo {
                nombre: "Lista.txt".into(),
                texto: Some("leche y pan".into())
            })
        );
    }

    #[test]
    fn entiende_comandos_de_la_lista() {
        assert_eq!(a("mi ip"), Some(Accion::Comando(Cmd::Ip)));
        assert_eq!(
            a("cuánto espacio libre hay"),
            Some(Accion::Comando(Cmd::Disco))
        );
        assert_eq!(
            a("ping a google.com"),
            Some(Accion::Comando(Cmd::Ping("google.com".into())))
        );
        assert_eq!(a("ejecutá rm -rf /"), Some(Accion::ComandoDesconocido));
        // Un destino de ping raro no se acepta.
        assert_eq!(a("ping a a;b"), None);
        assert_eq!(a("ping a -f"), None);
    }

    #[test]
    fn no_se_confunde() {
        assert_eq!(a("hola"), None);
        assert_eq!(a("qué hora es"), None);
        assert_eq!(a("cuánto es 2 más 2"), None);
    }

    #[test]
    fn nombres_y_carpetas_de_sistema() {
        assert!(nombre_valido("Fotos 2024"));
        assert!(nombre_valido("notas.txt"));
        assert!(!nombre_valido("../x"));
        assert!(!nombre_valido("a/b"));
        assert!(!nombre_valido("a\\b"));
        assert!(!nombre_valido(".oculto"));
        assert!(!nombre_valido("con.txt"));
        assert!(!nombre_valido(""));
        assert!(es_de_sistema(Path::new("C:\\Windows\\System32")));
        assert!(es_de_sistema(Path::new("/etc")));
        assert!(es_de_sistema(Path::new("/usr/bin")));
        assert!(es_de_sistema(Path::new("/")));
        assert!(!es_de_sistema(Path::new("/home/ana/fotos")));
        assert!(!es_de_sistema(Path::new("C:\\Users\\Ana\\Documentos")));
    }

    #[test]
    fn resume_wmic_y_acepta_abreviaturas() {
        let d = "Caption  FreeSpace     Size\nC:       346297237504  446298058752\n";
        assert_eq!(
            resumir(&Cmd::Disco, d).unwrap(),
            "C: 346,3 GB libres de 446,3 GB"
        );
        let m = "FreePhysicalMemory  TotalVisibleMemorySize\n2955908             4068776\n";
        assert_eq!(
            resumir(&Cmd::Memoria, m).unwrap(),
            "Memoria libre: 3,0 GB de 4,2 GB"
        );
        assert_eq!(
            a("metete en desca"),
            Some(Accion::Ir(Destino::Carpeta(Carpeta::Descargas)))
        );
        assert_eq!(
            a("crea asd.txt con el texto hola mundo"),
            Some(Accion::CrearArchivo {
                nombre: "asd.txt".into(),
                texto: Some("hola mundo".into())
            })
        );
    }

    #[test]
    fn distancia_y_parecidos() {
        assert_eq!(distancia("adescargas", "descargas"), 1);
        assert_eq!(distancia("hola", "hola"), 0);
        let c = vec![
            "Descargas".to_string(),
            "Escritorio".to_string(),
            "Documentos".to_string(),
        ];
        assert_eq!(parecido("adescargas", &c), Some(&c[0]));
        assert_eq!(parecido("escritorioo", &c), Some(&c[1]));
        assert_eq!(parecido("xyz", &c), None);
        assert_eq!(parecido("zzzzzzzz", &c), None);
    }

    #[test]
    fn saca_el_nombre_de_la_frase() {
        assert_eq!(nombre_en("quiero ir a la carpeta de Fotos"), "Fotos");
        assert_eq!(
            nombre_en("necesito una carpeta llamada Cuentas 2024"),
            "Cuentas 2024"
        );
        assert_eq!(nombre_en("quiero ir a"), "");
        assert_eq!(nombre_en("ordená"), "");
    }

    #[test]
    fn sinonimos_nuevos() {
        assert_eq!(
            a("metete en descargas"),
            Some(Accion::Ir(Destino::Carpeta(Carpeta::Descargas)))
        );
        assert_eq!(
            a("llevame al escritorio"),
            Some(Accion::Ir(Destino::Carpeta(Carpeta::Escritorio)))
        );
        assert_eq!(
            a("cómo se llama mi compu"),
            Some(Accion::Comando(Cmd::Hostname))
        );
        assert_eq!(
            a("cuánta ram me queda"),
            Some(Accion::Comando(Cmd::Memoria))
        );
        assert_eq!(
            a("cuánto disco me queda"),
            Some(Accion::Comando(Cmd::Disco))
        );
        assert_eq!(
            a("mostrame los procesos"),
            Some(Accion::Comando(Cmd::Procesos))
        );
        assert_eq!(a("qué ip tiene mi pc"), Some(Accion::Comando(Cmd::Ip)));
    }

    #[test]
    fn mide_y_formatea() {
        assert_eq!(humano(512), "512 B");
        assert_eq!(humano(1536), "1,5 KB");
        let dir = std::env::temp_dir().join(format!("velin-med-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.txt"), "12345").unwrap();
        fs::write(dir.join("sub/b.txt"), "123").unwrap();
        let m = medir(&dir, Duration::from_secs(5));
        assert_eq!(
            (m.bytes, m.archivos, m.carpetas, m.incompleta),
            (8, 2, 1, false)
        );
        assert_eq!(entradas_como(&dir, "A", false).len(), 1);
        assert_eq!(entradas_como(&dir, "sub", true).len(), 1);
        assert!(entradas_como(&dir, "nada", false).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
