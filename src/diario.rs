//! Cosas de todos los días: notas, temporizadores, contraseñas, sitios web y
//! conversión de unidades.
//!
//! Seguridad: las notas solo se agregan (nunca se borran ni se pisan); las contraseñas
//! salen del generador aleatorio del sistema operativo y no se guardan en ningún lado;
//! solo se abren direcciones http/https armadas por este código.

use crate::archivo_datos;
use crate::orden::normalizar;
use crate::plataforma;
use std::fs;
use std::io::Write;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diario {
    NotaNueva(String),
    NotasVer,
    NotasPendientes,
    NotasBuscar(String),
    NotaHecha(usize),
    Recordatorio {
        cuando: i64,
        texto: String,
    },
    RecordatoriosVer,
    RecordatorioCancelar(usize),
    Temporizador {
        segundos: u64,
        aviso: String,
    },
    Clave {
        largo: usize,
        numeros: bool,
        simbolos: bool,
    },
    Url {
        url: String,
        que: String,
    },
}

pub const MAX_SEGUNDOS: u64 = 24 * 3600;
pub const MAX_NOTA: usize = 500;

// ------------------------------------------------------------------ Números

fn numero(w: &str) -> Option<u64> {
    if let Ok(n) = w.parse::<u64>() {
        return Some(n);
    }
    Some(match w {
        "un" | "uno" | "una" => 1,
        "dos" => 2,
        "tres" => 3,
        "cuatro" => 4,
        "cinco" => 5,
        "seis" => 6,
        "siete" => 7,
        "ocho" => 8,
        "nueve" => 9,
        "diez" => 10,
        "once" => 11,
        "doce" => 12,
        "quince" => 15,
        "veinte" => 20,
        "treinta" => 30,
        "cuarenta" => 40,
        "cincuenta" => 50,
        "sesenta" => 60,
        _ => return None,
    })
}

/// Separa «5min» en «5 min» para poder leer los números pegados a la unidad.
fn separar(normal: &str) -> Vec<String> {
    let mut salida = Vec::new();
    for w in normal.split_whitespace() {
        let mut actual = String::new();
        let mut era_digito = false;
        for c in w.chars() {
            let es = c.is_ascii_digit();
            if !actual.is_empty() && es != era_digito && (es || era_digito) {
                salida.push(std::mem::take(&mut actual));
            }
            era_digito = es;
            actual.push(c);
        }
        if !actual.is_empty() {
            salida.push(actual);
        }
    }
    salida
}

fn unidad_de_tiempo(w: &str) -> Option<u64> {
    match w {
        "segundo" | "segundos" | "seg" | "segs" | "s" => Some(1),
        "minuto" | "minutos" | "min" | "mins" | "m" => Some(60),
        "hora" | "horas" | "hs" | "h" | "hr" | "hrs" => Some(3600),
        _ => None,
    }
}

/// Suma todo lo que diga la frase: «1 hora y 30 minutos», «media hora», «5min».
/// Devuelve los segundos y cuántas palabras consumió hasta la última parte de tiempo.
pub fn tiempo(normal: &str) -> Option<(u64, usize)> {
    let n = separar(normal);
    let mut total = 0u64;
    let mut ultimo = 0;
    let mut i = 0;
    while i < n.len() {
        let w = n[i].as_str();
        let sig = n.get(i + 1).map(String::as_str);
        let sig2 = n.get(i + 2).map(String::as_str);
        if w == "media" && sig.and_then(unidad_de_tiempo) == Some(3600) {
            total += 1800;
            i += 2;
            ultimo = i;
        } else if w == "cuarto"
            && sig == Some("de")
            && sig2.and_then(unidad_de_tiempo) == Some(3600)
        {
            total += 900;
            i += 3;
            ultimo = i;
        } else if let (Some(x), Some(m)) = (numero(w), sig.and_then(unidad_de_tiempo)) {
            total += x * m;
            i += 2;
            if n.get(i).map(String::as_str) == Some("y")
                && n.get(i + 1).map(String::as_str) == Some("media")
            {
                total += m / 2;
                i += 2;
            }
            ultimo = i;
        } else {
            i += 1;
        }
    }
    (total > 0).then_some((total, ultimo))
}

// -------------------------------------------------------------------- Notas

pub fn limpiar_nota(t: &str) -> Option<String> {
    let t: String = t
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let t = t.trim().trim_start_matches(':').trim();
    let t: String = t.chars().take(MAX_NOTA).collect();
    (!t.is_empty()).then_some(t)
}

pub fn guardar_nota(texto: &str) -> Result<(), String> {
    let ruta = archivo_datos("notas.txt").ok_or("No encuentro dónde guardar las notas.")?;
    if let Some(d) = ruta.parent() {
        let _ = fs::create_dir_all(d);
    }
    let segundos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta)
        .map_err(|e| e.to_string())?;
    writeln!(f, "{segundos}|{}", texto.replace(['\n', '\r'], " ")).map_err(|e| e.to_string())
}

/// Números de las notas marcadas como hechas (solo se agrega, nunca se borra).
pub fn leer_hechas() -> Vec<usize> {
    let Some(ruta) = archivo_datos("notas_hechas.txt") else {
        return Vec::new();
    };
    fs::read_to_string(ruta)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}

pub fn marcar_hecha(n: usize) -> Result<(), String> {
    if n == 0 || n > leer_notas().len() {
        return Err(format!("No existe la nota {n}."));
    }
    let ruta = archivo_datos("notas_hechas.txt").ok_or("No encuentro dónde guardar.")?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta)
        .map_err(|e| e.to_string())?;
    writeln!(f, "{n}").map_err(|e| e.to_string())
}

pub fn leer_notas() -> Vec<String> {
    let Some(ruta) = archivo_datos("notas.txt") else {
        return Vec::new();
    };
    fs::read_to_string(ruta)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('|').map(|(_, t)| t.to_string()))
        .collect()
}

// -------------------------------------------------------------- Contraseñas

const MINUSCULAS: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
const MAYUSCULAS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITOS: &[u8] = b"23456789";
const SIMBOLOS: &[u8] = b"!#$%&*+-=?@_";

/// Un número uniforme en `0..n` (por rechazo, sin sesgo de módulo).
fn al_azar(n: usize) -> Option<usize> {
    debug_assert!(n > 0 && n <= 256);
    let tope = 256 - 256 % n;
    loop {
        let mut b = [0u8; 1];
        if !plataforma::aleatorio(&mut b) {
            return None;
        }
        if usize::from(b[0]) < tope {
            return Some(usize::from(b[0]) % n);
        }
    }
}

pub fn generar_clave(largo: usize, numeros: bool, simbolos: bool) -> Option<String> {
    let mut grupos: Vec<&[u8]> = Vec::new();
    if numeros {
        grupos.push(DIGITOS);
    } else {
        grupos.extend([MINUSCULAS, MAYUSCULAS, DIGITOS]);
        if simbolos {
            grupos.push(SIMBOLOS);
        }
    }
    let todos: Vec<u8> = grupos.iter().flat_map(|g| g.iter().copied()).collect();
    let mut s: Vec<u8> = Vec::new();
    // Al menos uno de cada grupo (si hay lugar).
    if largo >= grupos.len() && !numeros {
        for g in &grupos {
            s.push(g[al_azar(g.len())?]);
        }
    }
    while s.len() < largo {
        s.push(todos[al_azar(todos.len())?]);
    }
    // Mezcla (Fisher-Yates).
    for i in (1..s.len()).rev() {
        s.swap(i, al_azar(i + 1)?);
    }
    String::from_utf8(s).ok()
}

// ---------------------------------------------------------------------- Web

const SITIOS: &[(&[&str], &str)] = &[
    (&["google"], "https://www.google.com"),
    (&["youtube", "you tube"], "https://www.youtube.com"),
    (&["gmail", "correo de google"], "https://mail.google.com"),
    (&["drive", "google drive"], "https://drive.google.com"),
    (
        &["maps", "google maps", "mapas"],
        "https://www.google.com/maps",
    ),
    (
        &["traductor", "google traductor"],
        "https://translate.google.com",
    ),
    (&["wikipedia"], "https://es.wikipedia.org"),
    (&["facebook", "face"], "https://www.facebook.com"),
    (&["instagram", "insta"], "https://www.instagram.com"),
    (&["twitter", "x"], "https://x.com"),
    (
        &["whatsapp web", "whatsapp", "wasap"],
        "https://web.whatsapp.com",
    ),
    (&["netflix"], "https://www.netflix.com"),
    (&["spotify"], "https://open.spotify.com"),
    (
        &["mercadolibre", "mercado libre"],
        "https://www.mercadolibre.com.ar",
    ),
    (&["github"], "https://github.com"),
    (&["outlook", "hotmail"], "https://outlook.live.com"),
    (&["linkedin"], "https://www.linkedin.com"),
    (&["twitch"], "https://www.twitch.tv"),
    (&["reddit"], "https://www.reddit.com"),
    (&["amazon"], "https://www.amazon.com"),
    (&["claude"], "https://claude.ai"),
    (&["chatgpt"], "https://chatgpt.com"),
    (
        &["clima", "el clima", "pronostico"],
        "https://www.google.com/search?q=clima",
    ),
    (&["noticias", "las noticias"], "https://news.google.com"),
];

const MOTORES: &[(&[&str], &str)] = &[
    (
        &[
            "google",
            "internet",
            "web",
            "navegador",
            "la web",
            "el navegador",
            "la red",
        ],
        "https://www.google.com/search?q=",
    ),
    (
        &["youtube"],
        "https://www.youtube.com/results?search_query=",
    ),
    (
        &["wikipedia"],
        "https://es.wikipedia.org/w/index.php?search=",
    ),
    (
        &["mercadolibre", "mercado libre"],
        "https://www.mercadolibre.com.ar/jm/search?as_word=",
    ),
    (
        &["maps", "google maps", "mapas"],
        "https://www.google.com/maps/search/?api=1&query=",
    ),
];

const DOMINIOS: &[&str] = &[
    "com", "ar", "org", "net", "edu", "gov", "io", "es", "tv", "me", "co", "app", "dev", "info",
    "uy", "cl", "br", "mx",
];

pub fn codificar(t: &str) -> String {
    let mut s = String::new();
    for b in t.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                s.push(b as char)
            }
            b' ' => s.push('+'),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

/// Solo http/https y solo caracteres que no pueden romper nada al abrirse.
pub fn url_segura(u: &str) -> bool {
    (u.starts_with("https://") || u.starts_with("http://"))
        && u.len() <= 2000
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&()*+,;=%".contains(c))
}

fn dominio_suelto(t: &str) -> Option<String> {
    let t = t.trim().trim_end_matches('/');
    let sin = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(t);
    let host = sin.split(['/', '?', '#']).next()?;
    let (_, tld) = host.rsplit_once('.')?;
    if !DOMINIOS.contains(&tld.to_lowercase().as_str())
        || host.starts_with('.')
        || host.contains("..")
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return None;
    }
    let url = if t.starts_with("http") {
        t.to_string()
    } else {
        format!("https://{t}")
    };
    url_segura(&url).then_some(url)
}

const RELLENO_WEB: &[&str] = &[
    "a",
    "al",
    "la",
    "el",
    "los",
    "las",
    "pagina",
    "web",
    "sitio",
    "de",
    "en",
    "mi",
    "me",
    "del",
    "pagina web",
    "por",
    "favor",
];

/// «youtube», «la página de youtube», «www.ejemplo.com» → una dirección.
pub fn sitio(original: &[&str], normales: &[&str]) -> Option<Diario> {
    let ini = normales
        .iter()
        .position(|w| !RELLENO_WEB.contains(w))
        .unwrap_or(normales.len());
    if ini >= normales.len() {
        return None;
    }
    let nombre = normales[ini..].join(" ");
    for (nombres, url) in SITIOS {
        if nombres.contains(&nombre.as_str()) {
            return Some(Diario::Url {
                url: (*url).to_string(),
                que: nombres[0].to_string(),
            });
        }
    }
    if original.len() == ini + 1 {
        let crudo = original[ini].trim_matches(|c| c == '.' || c == ',');
        let crudo = crudo
            .strip_prefix("www.")
            .map_or(crudo.to_string(), |r| format!("www.{r}"));
        if let Some(url) = dominio_suelto(&crudo) {
            let que = url.split("//").nth(1).unwrap_or(&url).to_string();
            return Some(Diario::Url { url, que });
        }
    }
    None
}

/// «buscá recetas en google», «buscame en youtube música relajante», «googlea X».
fn busqueda(original: &[&str], n: &[&str]) -> Option<Diario> {
    let verbo = n.iter().position(|w| {
        matches!(
            *w,
            "busca" | "buscame" | "buscar" | "googlea" | "googleame" | "investiga" | "investigame"
        )
    })?;
    if verbo > 4 {
        return None;
    }
    // Dónde dice «en <motor>»: (posición de «en», fin del nombre, dirección).
    let mut motor: Option<(usize, usize, &str)> = None;
    'buscar: for k in verbo + 1..n.len() {
        if n[k] != "en" && n[k] != "por" {
            continue;
        }
        for largo in [3usize, 2, 1] {
            let fin = k + 1 + largo;
            if fin > n.len() {
                continue;
            }
            let nombre = n[k + 1..fin].join(" ");
            if let Some((_, url)) = MOTORES.iter().find(|(ns, _)| ns.contains(&nombre.as_str())) {
                motor = Some((k, fin, url));
                break 'buscar;
            }
        }
    }
    let (url_motor, antes, despues): (&str, Vec<&str>, Vec<&str>) = match motor {
        Some((k, fin, url)) => (
            url,
            original[verbo + 1..k].to_vec(),
            original[fin..].to_vec(),
        ),
        None if n[verbo].starts_with("google") => {
            (MOTORES[0].1, original[verbo + 1..].to_vec(), Vec::new())
        }
        None => return None,
    };
    let mut consulta: Vec<&str> = if antes.is_empty() { despues } else { antes };
    while matches!(
        consulta.first().map(|w| normalizar(w)).as_deref(),
        Some("en" | "sobre" | "de" | "por" | "que")
    ) {
        consulta.remove(0);
    }
    if consulta.is_empty() {
        return None;
    }
    let q = consulta.join(" ");
    let q: String = q.chars().take(200).collect();
    let url = format!("{url_motor}{}", codificar(&q));
    url_segura(&url).then_some(Diario::Url {
        url,
        que: format!("buscar «{q}»"),
    })
}

// -------------------------------------------------------------- Interpretar

/// Interpreta la frase; `original` conserva mayúsculas.
pub fn interpretar(original: &str, normal: &str) -> Option<Diario> {
    let o: Vec<&str> = original.split_whitespace().collect();
    let limpio = normal.replace(['¿', '?', '!', '¡', ':'], "");
    let n: Vec<&str> = limpio.split_whitespace().collect();
    if o.len() != n.len() || n.is_empty() {
        return None;
    }
    let t = n.join(" ");

    // Recordatorios con fecha y hora.
    if let Some(f) = plataforma::ahora() {
        if let Some((cuando, texto)) = crate::recordatorios::interpretar(
            original,
            normal,
            f,
            crate::recordatorios::desfase_local(),
        ) {
            return Some(Diario::Recordatorio { cuando, texto });
        }
    }
    if matches!(
        t.as_str(),
        "recordatorios"
            | "mis recordatorios"
            | "ver recordatorios"
            | "que recordatorios tengo"
            | "mostrame los recordatorios"
            | "mostrame mis recordatorios"
            | "recordatorios pendientes"
            | "que me tenes que recordar"
    ) {
        return Some(Diario::RecordatoriosVer);
    }
    if matches!(
        n[0],
        "cancela" | "cancelame" | "anula" | "borra" | "saca" | "elimina"
    ) && n.contains(&"recordatorio")
    {
        if let Some(num) = n.iter().find_map(|w| w.parse::<usize>().ok()) {
            return Some(Diario::RecordatorioCancelar(num));
        }
    }
    // Ver notas
    if matches!(
        t.as_str(),
        "notas"
            | "mis notas"
            | "ver notas"
            | "ver mis notas"
            | "mostrame las notas"
            | "mostrame mis notas"
            | "lista de notas"
            | "que anote"
            | "que tengo anotado"
            | "que anotaste"
            | "leeme las notas"
            | "abri mis notas"
            | "mis apuntes"
            | "que apunte"
            | "que tengo apuntado"
    ) {
        return Some(Diario::NotasVer);
    }
    if matches!(
        t.as_str(),
        "notas pendientes"
            | "mis notas pendientes"
            | "que tengo pendiente"
            | "que me falta"
            | "pendientes"
            | "mis pendientes"
    ) {
        return Some(Diario::NotasPendientes);
    }
    // Buscar en las notas: «buscá en mis notas pan», «notas sobre pan».
    if let Some(p) = n.iter().position(|w| *w == "notas") {
        let busca =
            matches!(n[0], "busca" | "buscame" | "buscar" | "encontra") || n.contains(&"sobre");
        if busca || (n[0] == "notas" && matches!(n.get(1), Some(&"sobre" | &"de" | &"con"))) {
            let ini = n[p + 1..]
                .iter()
                .position(|w| {
                    !matches!(
                        *w,
                        "sobre" | "de" | "con" | "que" | "digan" | "menciones" | "el" | "la"
                    )
                })
                .map_or(n.len(), |i| p + 1 + i);
            let q = n[ini..].join(" ");
            if !q.is_empty() {
                return Some(Diario::NotasBuscar(q));
            }
        }
    }
    // Marcar una nota como hecha: «marcá la nota 2 como hecha», «tachá la 3».
    if matches!(
        n[0],
        "marca" | "marcame" | "tacha" | "tachame" | "completa" | "termina" | "da"
    ) && (n.contains(&"nota") || matches!(n[0], "tacha" | "tachame"))
    {
        if let Some(num) = n.iter().find_map(|w| w.parse::<usize>().ok()) {
            return Some(Diario::NotaHecha(num));
        }
    }
    // Anotar
    let k = match n[0] {
        "anota" | "anotame" | "apunta" | "apuntame" | "anotar" | "apuntar" | "nota" | "notame" => 1,
        "toma" | "tomame" | "guarda" | "guardame" if n.get(1) == Some(&"nota") => 2,
        "nueva" | "nuevo" if n.get(1) == Some(&"nota") => 2,
        "crea" | "creame" | "agrega" | "agregame" | "agregar" | "suma"
            if n.get(1) == Some(&"una") && n.get(2) == Some(&"nota") =>
        {
            3
        }
        _ => 0,
    };
    if k > 0 {
        let mut c = k;
        while c < n.len()
            && matches!(
                n[c],
                "que" | "de" | "esto" | "lo" | "siguiente" | "nota" | "una" | "esta"
            )
        {
            c += 1;
        }
        let resto = o[c.min(o.len())..].join(" ");
        return limpiar_nota(&resto).map(Diario::NotaNueva);
    }
    if let Some(r) = original.trim().strip_prefix("nota:") {
        return limpiar_nota(r).map(Diario::NotaNueva);
    }

    // Temporizador / aviso
    let pide_aviso = n.iter().any(|w| {
        matches!(
            *w,
            "temporizador" | "timer" | "alarma" | "cuenta" | "cronometro"
        )
    }) || matches!(
        n[0],
        "avisame" | "recordame" | "despertame" | "avisarme" | "recordarme"
    );
    if pide_aviso {
        if let Some((segundos, fin)) = tiempo(&t) {
            if segundos <= MAX_SEGUNDOS {
                let mut ini = fin.min(o.len());
                // Los índices de `tiempo` son de la frase separada; con unidades pegadas pueden correrse.
                if separar(&t).len() != n.len() {
                    ini = n.len();
                }
                let mut resto: Vec<&str> = o[ini..].to_vec();
                while matches!(
                    resto.first().map(|w| normalizar(w)).as_deref(),
                    Some("de" | "que" | "para" | "y")
                ) {
                    resto.remove(0);
                }
                let aviso =
                    limpiar_nota(&resto.join(" ")).unwrap_or_else(|| "Se cumplió el tiempo".into());
                return Some(Diario::Temporizador { segundos, aviso });
            }
        }
        return None;
    }

    // Contraseñas
    let nombre_clave = n.iter().any(|w| {
        matches!(
            *w,
            "contrasena"
                | "contrasenas"
                | "contraseña"
                | "contraseñas"
                | "password"
                | "clave"
                | "pin"
                | "passwords"
        )
    });
    let verbo_clave = n.iter().any(|w| {
        matches!(
            *w,
            "genera"
                | "generame"
                | "crea"
                | "creame"
                | "haceme"
                | "dame"
                | "damela"
                | "damelo"
                | "necesito"
                | "quiero"
                | "armame"
                | "pasame"
                | "inventa"
                | "inventame"
                | "generar"
                | "crear"
                | "segura"
                | "aleatoria"
                | "random"
        )
    });
    if nombre_clave && verbo_clave && !n.contains(&"wifi") {
        let numeros = n
            .iter()
            .any(|w| matches!(*w, "pin" | "numeros" | "digitos" | "numerica" | "numerico"));
        let simbolos = !n.windows(2).any(|p| p == ["sin", "simbolos"]) && !numeros;
        let largo = separar(&t)
            .iter()
            .filter_map(|w| w.parse::<usize>().ok())
            .next()
            .unwrap_or(if numeros { 6 } else { 16 })
            .clamp(4, 64);
        return Some(Diario::Clave {
            largo,
            numeros,
            simbolos,
        });
    }

    // Webs
    if let Some(b) = busqueda(&o, &n) {
        return Some(b);
    }
    if matches!(
        n[0],
        "abri"
            | "abrir"
            | "abrime"
            | "abre"
            | "entra"
            | "entrar"
            | "anda"
            | "ir"
            | "ve"
            | "mostrame"
            | "ponme"
            | "poneme"
            | "pone"
            | "visita"
            | "visitar"
            | "navega"
            | "navegar"
    ) && n.len() > 1
    {
        return sitio(&o[1..], &n[1..]);
    }
    if n.len() == 1 || t == "ir a youtube" {
        return sitio(&o, &n).filter(|_| n[0] != "x" && n[0] != "clima" && n[0] != "maps");
    }
    None
}

// ---------------------------------------------------------------- Unidades

#[derive(Clone, Copy, PartialEq)]
enum Magnitud {
    Longitud,
    Masa,
    Volumen,
    Temperatura,
}

type Unidad = (&'static [&'static str], Magnitud, f64, &'static str);

const UNIDADES: &[Unidad] = &[
    (
        &["km", "kms", "kilometro", "kilometros"],
        Magnitud::Longitud,
        1000.0,
        "km",
    ),
    (
        &["m", "mts", "metro", "metros"],
        Magnitud::Longitud,
        1.0,
        "m",
    ),
    (
        &["cm", "centimetro", "centimetros"],
        Magnitud::Longitud,
        0.01,
        "cm",
    ),
    (
        &["mm", "milimetro", "milimetros"],
        Magnitud::Longitud,
        0.001,
        "mm",
    ),
    (
        &["milla", "millas", "mi"],
        Magnitud::Longitud,
        1609.344,
        "millas",
    ),
    (&["pie", "pies", "ft"], Magnitud::Longitud, 0.3048, "pies"),
    (
        &["pulgada", "pulgadas", "in"],
        Magnitud::Longitud,
        0.0254,
        "pulgadas",
    ),
    (&["yarda", "yardas"], Magnitud::Longitud, 0.9144, "yardas"),
    (
        &["kg", "kgs", "kilo", "kilos", "kilogramo", "kilogramos"],
        Magnitud::Masa,
        1.0,
        "kg",
    ),
    (&["g", "gr", "gramo", "gramos"], Magnitud::Masa, 0.001, "g"),
    (
        &["libra", "libras", "lb", "lbs"],
        Magnitud::Masa,
        0.453_592_37,
        "libras",
    ),
    (
        &["onza", "onzas", "oz"],
        Magnitud::Masa,
        0.028_349_523,
        "onzas",
    ),
    (
        &["tonelada", "toneladas"],
        Magnitud::Masa,
        1000.0,
        "toneladas",
    ),
    (
        &["l", "lt", "lts", "litro", "litros"],
        Magnitud::Volumen,
        1.0,
        "litros",
    ),
    (
        &["ml", "mililitro", "mililitros"],
        Magnitud::Volumen,
        0.001,
        "ml",
    ),
    (
        &["galon", "galones"],
        Magnitud::Volumen,
        3.785_411_784,
        "galones",
    ),
    (
        &["celsius", "centigrados", "c"],
        Magnitud::Temperatura,
        0.0,
        "°C",
    ),
    (&["fahrenheit", "f"], Magnitud::Temperatura, 0.0, "°F"),
    (&["kelvin", "k"], Magnitud::Temperatura, 0.0, "K"),
];

fn formatear(x: f64) -> String {
    let r = (x * 10_000.0).round() / 10_000.0;
    let mut s = format!("{r:.4}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s.replace('.', ",")
}

fn a_base(valor: f64, u: &Unidad) -> f64 {
    if u.1 != Magnitud::Temperatura {
        return valor * u.2;
    }
    match u.3 {
        "°F" => (valor - 32.0) * 5.0 / 9.0 + 273.15,
        "°C" => valor + 273.15,
        _ => valor,
    }
}

fn de_base(base: f64, u: &Unidad) -> f64 {
    if u.1 != Magnitud::Temperatura {
        return base / u.2;
    }
    match u.3 {
        "°F" => (base - 273.15) * 9.0 / 5.0 + 32.0,
        "°C" => base - 273.15,
        _ => base,
    }
}

/// «10 km en millas», «cuántos kilos son 150 libras», «100 f a c».
pub fn convertir(normal: &str) -> Option<String> {
    let limpio = normal.replace(['¿', '?', '!', '¡'], "");
    let n = separar(&limpio);
    let pide = n.iter().any(|w| {
        matches!(
            w.as_str(),
            "a" | "en"
                | "son"
                | "equivale"
                | "equivalen"
                | "convertir"
                | "convertime"
                | "pasar"
                | "pasame"
                | "cuantos"
                | "cuantas"
                | "cuanto"
                | "cuanta"
        )
    });
    if !pide {
        return None;
    }
    let (pos_num, valor) = n.iter().enumerate().find_map(|(i, w)| {
        w.replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| (i, v))
    })?;
    let mut hallados: Vec<(usize, &Unidad)> = Vec::new();
    for (i, w) in n.iter().enumerate() {
        if i == pos_num {
            continue;
        }
        if let Some(u) = UNIDADES.iter().find(|u| u.0.contains(&w.as_str())) {
            hallados.push((i, u));
        }
    }
    if hallados.len() != 2 || hallados[0].1 .1 != hallados[1].1 .1 {
        return None;
    }
    // «cuántos kilos son 150 libras»: la primera unidad es la de destino.
    let (desde, hasta) = if hallados[0].0 < pos_num {
        (hallados[1].1, hallados[0].1)
    } else {
        (hallados[0].1, hallados[1].1)
    };
    let res = de_base(a_base(valor, desde), hasta);
    Some(format!(
        "{} {} son {} {}.",
        formatear(valor),
        desde.3,
        formatear(res),
        hasta.3
    ))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn d(t: &str) -> Option<Diario> {
        interpretar(t, &normalizar(t))
    }

    #[test]
    fn entiende_tiempos() {
        assert_eq!(tiempo("10 minutos").unwrap().0, 600);
        assert_eq!(tiempo("media hora").unwrap().0, 1800);
        assert_eq!(tiempo("1 hora y 30 minutos").unwrap().0, 5400);
        assert_eq!(tiempo("una hora y media").unwrap().0, 5400);
        assert_eq!(tiempo("5min").unwrap().0, 300);
        assert_eq!(tiempo("un cuarto de hora").unwrap().0, 900);
        assert_eq!(tiempo("treinta segundos").unwrap().0, 30);
        assert!(tiempo("hola").is_none());
    }

    #[test]
    fn temporizadores() {
        assert_eq!(
            d("poneme un temporizador de 10 minutos"),
            Some(Diario::Temporizador {
                segundos: 600,
                aviso: "Se cumplió el tiempo".into()
            })
        );
        assert_eq!(
            d("recordame en media hora de sacar la pizza"),
            Some(Diario::Temporizador {
                segundos: 1800,
                aviso: "sacar la pizza".into()
            })
        );
        assert_eq!(
            d("avisame en 5min"),
            Some(Diario::Temporizador {
                segundos: 300,
                aviso: "Se cumplió el tiempo".into()
            })
        );
        assert_eq!(d("avisame cuando termine"), None);
        assert_eq!(d("temporizador de 99 horas"), None);
    }

    #[test]
    fn notas() {
        assert_eq!(
            d("anotá comprar leche"),
            Some(Diario::NotaNueva("comprar leche".into()))
        );
        assert_eq!(
            d("anotame que mañana llamo a Juan"),
            Some(Diario::NotaNueva("mañana llamo a Juan".into()))
        );
        assert_eq!(
            d("tomá nota: Pagar la luz"),
            Some(Diario::NotaNueva("Pagar la luz".into()))
        );
        assert_eq!(d("mis notas"), Some(Diario::NotasVer));
        assert_eq!(d("anotá"), None);
        assert_eq!(d("notas pendientes"), Some(Diario::NotasPendientes));
        assert_eq!(
            d("buscá en mis notas pan"),
            Some(Diario::NotasBuscar("pan".into()))
        );
        assert_eq!(
            d("notas sobre el viaje"),
            Some(Diario::NotasBuscar("viaje".into()))
        );
        assert_eq!(d("marcá la nota 2 como hecha"), Some(Diario::NotaHecha(2)));
        assert_eq!(d("tachá la 3"), Some(Diario::NotaHecha(3)));
        assert_ne!(
            d("buscá recetas en google"),
            Some(Diario::NotasBuscar("recetas".into()))
        );
    }

    #[test]
    fn contrasenas() {
        assert_eq!(
            d("generame una contraseña de 20 caracteres"),
            Some(Diario::Clave {
                largo: 20,
                numeros: false,
                simbolos: true
            })
        );
        assert_eq!(
            d("haceme un pin de 4 digitos"),
            Some(Diario::Clave {
                largo: 4,
                numeros: true,
                simbolos: false
            })
        );
        assert_eq!(d("mi clave de wifi es larga"), None);
        let c = generar_clave(16, false, true).unwrap();
        assert_eq!(c.chars().count(), 16);
        assert!(c.chars().any(|c| c.is_ascii_digit()));
        assert!(c.chars().any(|c| c.is_ascii_uppercase()));
        assert!(c.chars().any(|c| c.is_ascii_lowercase()));
        assert!(generar_clave(6, true, false)
            .unwrap()
            .chars()
            .all(|c| c.is_ascii_digit()));
        assert_ne!(
            generar_clave(24, false, false),
            generar_clave(24, false, false)
        );
    }

    #[test]
    fn webs() {
        let url = |t: &str| match d(t) {
            Some(Diario::Url { url, .. }) => Some(url),
            _ => None,
        };
        assert_eq!(
            url("abrí youtube").as_deref(),
            Some("https://www.youtube.com")
        );
        assert_eq!(
            url("entrá a la página de mercado libre").as_deref(),
            Some("https://www.mercadolibre.com.ar")
        );
        assert_eq!(
            url("abrí www.ejemplo.com.ar").as_deref(),
            Some("https://www.ejemplo.com.ar")
        );
        assert_eq!(
            url("buscá recetas de tarta en google").as_deref(),
            Some("https://www.google.com/search?q=recetas+de+tarta")
        );
        assert_eq!(
            url("buscame en youtube música relajante").as_deref(),
            Some("https://www.youtube.com/results?search_query=m%C3%BAsica+relajante")
        );
        assert_eq!(
            url("ponete a buscar en google el clima en rosario").as_deref(),
            Some("https://www.google.com/search?q=el+clima+en+rosario")
        );
        assert_eq!(
            url("googlea precio del dolar").as_deref(),
            Some("https://www.google.com/search?q=precio+del+dolar")
        );
        assert_eq!(url("abrí informe.pdf"), None);
        assert_eq!(url("abrí la calculadora"), None);
        assert_eq!(url("buscá el informe"), None);
    }

    #[test]
    fn urls_seguras() {
        assert!(url_segura("https://www.google.com/search?q=a+b"));
        assert!(!url_segura("javascript:alert(1)"));
        assert!(!url_segura("file:///etc/passwd"));
        assert!(!url_segura("https://a.com/ \"x\""));
        assert!(!url_segura("https://a.com/`x`"));
        assert_eq!(codificar("a&b=c d"), "a%26b%3Dc+d");
    }

    #[test]
    fn unidades() {
        assert_eq!(
            convertir("10 km en millas").unwrap(),
            "10 km son 6,2137 millas."
        );
        assert_eq!(
            convertir("cuantos kilos son 150 libras").unwrap(),
            "150 libras son 68,0389 kg."
        );
        assert_eq!(convertir("100 f a c").unwrap(), "100 °F son 37,7778 °C.");
        assert_eq!(
            convertir("0 celsius a fahrenheit").unwrap(),
            "0 °C son 32 °F."
        );
        assert!(convertir("10 km en libras").is_none());
        assert!(convertir("hola").is_none());
    }
}
