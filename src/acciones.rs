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

fn destino(original: &[&str], normales: &[&str]) -> Option<Destino> {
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
        let k = n.iter().position(|w| {
            matches!(
                *w,
                "carpeta" | "directorio" | "archivo" | "documento" | "txt"
            )
        });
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
        }
    }
}

/// Corre un comando fijo (sin shell) con un tope de tiempo. Devuelve la salida y si terminó bien.
pub fn correr(c: &Cmd, tope: Duration) -> Result<(String, bool), String> {
    let (prog, args) = linea(c);
    let mut hijo = Command::new(&prog)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("no pude ejecutar {prog}: {e}"))?;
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
        salida.push_str(&String::from_utf8_lossy(&b));
    }
    if salida.trim().is_empty() {
        if let Some(mut p) = hijo.stderr.take() {
            let mut b = Vec::new();
            let _ = p.by_ref().take(20_000).read_to_end(&mut b);
            salida.push_str(&String::from_utf8_lossy(&b));
        }
    }
    Ok((salida, estado.success()))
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
pub fn entradas_como(carpeta: &Path, nombre: &str, solo_carpetas: bool) -> Vec<PathBuf> {
    let buscado = normalizar(nombre);
    let Ok(rd) = fs::read_dir(carpeta) else {
        return vec![];
    };
    let todas: Vec<PathBuf> = rd
        .flatten()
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

/// Las cosas que el modelo de lenguaje puede elegir cuando las reglas no entendieron
/// el pedido. Solo elige una letra: lo demás lo arma y valida el código.
pub const OPCIONES: &[&str] = &[
    "ir a una carpeta",
    "ver qué hay dentro de una carpeta",
    "decir cuánto pesa un archivo o una carpeta",
    "crear una carpeta",
    "crear un archivo",
    "abrir un archivo, una carpeta o un programa",
    "buscar un archivo",
    "ordenar una carpeta",
    "mostrar datos de la computadora (red, disco, memoria, procesos)",
    "ninguna de las anteriores",
];

pub const LETRAS: &[char] = &['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J'];

/// Lo que se le muestra al modelo.
pub fn pregunta_de_opciones(texto: &str) -> String {
    let mut p = format!("Pedido: «{}»\nElegí qué quiere hacer:\n", texto.trim());
    for (l, o) in LETRAS.iter().zip(OPCIONES) {
        p.push_str(&format!("{l}) {o}\n"));
    }
    p.push_str("Respondé solo con la letra.");
    p
}

pub const SISTEMA_ELEGIR: &str =
    "Sos un clasificador de pedidos para un asistente de computadora. Respondés únicamente con una letra.";

const PARA_NOMBRE: &[&str] = &[
    "entrar",
    "entra",
    "saber",
    "cambiar",
    "cambia",
    "mostrar",
    "direccion",
    "red",
    "programas",
    "estan",
    "andando",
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
    "mostrar",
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
];

/// La frase que las reglas sí entienden para la opción elegida (o `None`).
pub fn frase_para(opcion: usize, texto: &str) -> Option<String> {
    let limpio = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let nombre = texto
        .split_whitespace()
        .map(limpio)
        .filter(|w| !w.is_empty() && !PARA_NOMBRE.contains(&normalizar(w).as_str()))
        .take(4)
        .collect::<Vec<_>>()
        .join(" ");
    let n = normalizar(texto);
    let tiene = |xs: &[&str]| n.split_whitespace().any(|w| xs.contains(&w));
    let con_nombre = |f: &str| (!nombre.is_empty()).then(|| format!("{f} {nombre}"));
    match opcion {
        0 => con_nombre("anda a"),
        1 => Some(con_nombre("que hay en").unwrap_or_else(|| "que hay aca".into())),
        2 => Some(con_nombre("cuanto pesa").unwrap_or_else(|| "cuanto pesa esta carpeta".into())),
        3 => con_nombre("crea una carpeta"),
        4 => con_nombre("crea un archivo"),
        5 => con_nombre("abri"),
        6 => con_nombre("busca"),
        7 => con_nombre("ordena"),
        8 if tiene(&["ip", "red", "internet", "wifi"]) => Some("mi ip".into()),
        8 if tiene(&["disco", "espacio", "almacenamiento"]) => Some("espacio libre".into()),
        8 if tiene(&["memoria", "ram"]) => Some("ram libre".into()),
        8 if tiene(&["proceso", "procesos", "corriendo"]) => Some("procesos".into()),
        _ => None,
    }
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
    fn arma_frases_para_lo_que_elige_el_modelo() {
        assert_eq!(
            frase_para(0, "quiero ir a la carpeta de fotos").as_deref(),
            Some("anda a fotos")
        );
        assert_eq!(
            frase_para(1, "mostrame lo que tengo acá").as_deref(),
            Some("que hay aca")
        );
        assert_eq!(
            frase_para(2, "cuánto ocupa Descargas").as_deref(),
            Some("cuanto pesa Descargas")
        );
        assert_eq!(
            frase_para(3, "necesito una carpeta llamada Cuentas 2024").as_deref(),
            Some("crea una carpeta Cuentas 2024")
        );
        assert_eq!(
            frase_para(8, "quiero saber mi red").as_deref(),
            Some("mi ip")
        );
        assert_eq!(frase_para(8, "algo raro"), None);
        assert_eq!(frase_para(9, "nada"), None);
        assert_eq!(frase_para(0, "quiero ir a"), None);
        // Y lo que arma lo entienden las reglas.
        let f = frase_para(2, "cuánto ocupa Descargas").unwrap();
        assert!(interpretar(&f, &normalizar(&f)).is_some());
        let f = frase_para(1, "mostrame lo que tengo acá").unwrap();
        assert!(interpretar(&f, &normalizar(&f)).is_some());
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
