//! Cliente mínimo de FreeLLMAPI (https://github.com/tashfeenahmed/freellmapi), un
//! enrutador local con interfaz compatible con OpenAI.
//!
//! - Solo HTTP simple (sin TLS): pensado para un servidor en tu propia compu o red local.
//!   Se rechazan direcciones públicas para que la clave nunca viaje por internet sin cifrar.
//! - La configuración queda en `api.txt` (se agrega al final, la última línea de cada dato manda).
//! - Solo manda el texto de la pregunta o del proyecto. Nunca archivos ni rutas.
//! - Lo que devuelve es texto: nunca se ejecuta.

use crate::archivo_datos;
use crate::json::{self, Json};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

pub const URL_PREDETERMINADA: &str = "http://localhost:3001";
const TOPE_RESPUESTA: usize = 2_000_000;
const PLAZO_TOTAL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub url: String,
    pub clave: String,
}

pub struct Respuesta {
    pub texto: String,
    /// Quién contestó, según el encabezado `X-Routed-Via`.
    pub via: Option<String>,
}

/// Una dirección `http://host:puerto` ya validada.
#[derive(Debug, PartialEq, Eq)]
pub struct Destino {
    pub host: String,
    pub puerto: u16,
}

fn es_red_privada(host: &str) -> bool {
    if host == "localhost" || host == "::1" || host == "[::1]" {
        return true;
    }
    let partes: Vec<u8> = host.split('.').filter_map(|p| p.parse().ok()).collect();
    if partes.len() != 4 || host.split('.').count() != 4 {
        return false;
    }
    matches!(
        (partes[0], partes[1]),
        (127, _) | (10, _) | (192, 168) | (172, 16..=31)
    )
}

pub fn destino(url: &str) -> Result<Destino, String> {
    let url = url.trim().trim_end_matches('/');
    if url.starts_with("https://") {
        return Err(
            "Solo hablo HTTP simple (http://...). FreeLLMAPI corre en tu compu, así que usá http://localhost:3001."
                .into(),
        );
    }
    let resto = url
        .strip_prefix("http://")
        .ok_or("La dirección tiene que empezar con http://")?;
    if resto.contains('/') || resto.is_empty() {
        return Err("Poné solo http://host:puerto, sin ruta.".into());
    }
    let (host, puerto) = match resto.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || h.starts_with('[') => (
            h,
            p.parse::<u16>()
                .map_err(|_| "El puerto no es un número válido.".to_string())?,
        ),
        _ => (resto, 80),
    };
    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
    {
        return Err("El nombre del servidor tiene caracteres raros.".into());
    }
    if !es_red_privada(host) {
        return Err(
            "Solo acepto servidores de tu compu o tu red local (localhost, 127.x, 10.x, 192.168.x, 172.16-31.x), \
             porque sin HTTPS la clave viajaría sin cifrar."
                .into(),
        );
    }
    Ok(Destino {
        host: host.trim_matches(['[', ']']).to_string(),
        puerto,
    })
}

pub fn clave_valida(c: &str) -> bool {
    !c.is_empty()
        && c.len() <= 200
        && c.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+' | '/' | '=')
        })
}

fn ruta_config() -> Option<std::path::PathBuf> {
    archivo_datos("api.txt")
}

pub fn leer_config() -> Option<Config> {
    interpretar_config(&fs::read_to_string(ruta_config()?).ok()?)
}

pub fn interpretar_config(texto: &str) -> Option<Config> {
    let mut url = None;
    let mut clave = None;
    for l in texto.lines() {
        if let Some(v) = l.strip_prefix("url=") {
            url = Some(v.trim().to_string());
        } else if let Some(v) = l.strip_prefix("clave=") {
            clave = Some(v.trim().to_string());
        } else if l.trim() == "apagada" {
            url = None;
            clave = None;
        }
    }
    let (url, clave) = (url?, clave?);
    (destino(&url).is_ok() && clave_valida(&clave)).then_some(Config { url, clave })
}

pub fn guardar_config(c: &Config) -> Result<(), String> {
    let ruta = ruta_config().ok_or("No encuentro dónde guardar los datos.")?;
    if let Some(d) = ruta.parent() {
        let _ = fs::create_dir_all(d);
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
        .map_err(|e| e.to_string())?;
    writeln!(f, "url={}\nclave={}", c.url, c.clave).map_err(|e| e.to_string())
}

pub fn apagar() -> Result<(), String> {
    let ruta = ruta_config().ok_or("No encuentro dónde guardar los datos.")?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta)
        .map_err(|e| e.to_string())?;
    writeln!(f, "apagada").map_err(|e| e.to_string())
}

#[cfg(test)]
pub fn pedido_json(sistema: &str, usuario: &str, tope_tokens: u32) -> String {
    pedido_mensajes(&[("system", sistema), ("user", usuario)], tope_tokens)
}

/// Pedido con una lista de mensajes `(rol, texto)`; los roles los fija este código.
pub fn pedido_mensajes(mensajes: &[(&str, &str)], tope_tokens: u32) -> String {
    let lista: Vec<String> = mensajes
        .iter()
        .map(|(rol, texto)| {
            let rol = if matches!(*rol, "system" | "assistant") {
                *rol
            } else {
                "user"
            };
            format!("{{\"role\":\"{rol}\",\"content\":{}}}", json::cadena(texto))
        })
        .collect();
    format!(
        "{{\"model\":\"auto:smart\",\"max_tokens\":{tope_tokens},\"temperature\":0.4,\"messages\":[{}]}}",
        lista.join(",")
    )
}

/// Separa encabezados y cuerpo, y deshace `Transfer-Encoding: chunked`.
pub fn cuerpo_http(crudo: &[u8]) -> Result<(u16, Option<String>, Vec<u8>), String> {
    let fin = crudo
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("Respuesta incompleta del servidor.")?;
    let cabeza = String::from_utf8_lossy(&crudo[..fin]).to_string();
    let cuerpo = &crudo[fin + 4..];
    let mut lineas = cabeza.lines();
    let estado: u16 = lineas
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or("Respuesta rara del servidor.")?;
    let mut chunked = false;
    let mut via = None;
    for l in lineas {
        let Some((k, v)) = l.split_once(':') else {
            continue;
        };
        match k.trim().to_ascii_lowercase().as_str() {
            "transfer-encoding" if v.to_ascii_lowercase().contains("chunked") => chunked = true,
            "x-routed-via" => via = Some(v.trim().chars().take(80).collect()),
            _ => {}
        }
    }
    if !chunked {
        return Ok((estado, via, cuerpo.to_vec()));
    }
    let mut salida = Vec::new();
    let mut resto = cuerpo;
    loop {
        let fin = resto
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("Respuesta cortada.")?;
        let tam = std::str::from_utf8(&resto[..fin])
            .ok()
            .and_then(|t| usize::from_str_radix(t.split(';').next()?.trim(), 16).ok())
            .ok_or("Respuesta rara del servidor.")?;
        resto = &resto[fin + 2..];
        if tam == 0 {
            break;
        }
        if resto.len() < tam {
            return Err("Respuesta cortada.".into());
        }
        salida.extend_from_slice(&resto[..tam]);
        resto = resto.get(tam + 2..).ok_or("Respuesta cortada.")?;
    }
    Ok((estado, via, salida))
}

/// Algunos modelos devuelven su razonamiento entre `<think>…</think>`: se descarta.
pub fn sin_razonamiento(t: &str) -> String {
    let mut s = t.to_string();
    while let Some(a) = s.find("<think>") {
        match s[a..].find("</think>") {
            Some(f) => s.replace_range(a..a + f + "</think>".len(), ""),
            None => {
                s.truncate(a);
                break;
            }
        }
    }
    s.trim().to_string()
}

pub fn texto_de_respuesta(cuerpo: &str) -> Result<String, String> {
    let j = json::leer(cuerpo).ok_or("La respuesta no es JSON válido.")?;
    if let Some(e) = j.campo("error") {
        let m = e
            .campo("message")
            .and_then(Json::texto)
            .or_else(|| e.texto())
            .unwrap_or("error sin detalle");
        return Err(m.chars().take(200).collect());
    }
    j.campo("choices")
        .and_then(|c| c.elemento(0))
        .and_then(|c| c.campo("message"))
        .and_then(|m| m.campo("content"))
        .and_then(Json::texto)
        .map(sin_razonamiento)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "La API contestó vacío.".into())
}

pub fn consultar(
    cfg: &Config,
    sistema: &str,
    usuario: &str,
    tope_tokens: u32,
) -> Result<Respuesta, String> {
    consultar_mensajes(cfg, &[("system", sistema), ("user", usuario)], tope_tokens)
}

pub fn consultar_mensajes(
    cfg: &Config,
    mensajes: &[(&str, &str)],
    tope_tokens: u32,
) -> Result<Respuesta, String> {
    let d = destino(&cfg.url)?;
    let direccion = (d.host.as_str(), d.puerto)
        .to_socket_addrs()
        .map_err(|e| format!("No encuentro el servidor: {e}"))?
        .next()
        .ok_or("No encuentro el servidor.")?;
    let mut s = TcpStream::connect_timeout(&direccion, Duration::from_secs(3)).map_err(|_| {
        format!(
            "No pude conectar con {}. ¿Está andando FreeLLMAPI?",
            cfg.url
        )
    })?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    let cuerpo = pedido_mensajes(mensajes, tope_tokens);
    let pedido = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Bearer {}\r\n\
         Content-Type: application/json\r\nAccept: application/json\r\nConnection: close\r\n\
         Content-Length: {}\r\n\r\n{cuerpo}",
        d.host,
        d.puerto,
        cfg.clave,
        cuerpo.len()
    );
    s.write_all(pedido.as_bytes())
        .map_err(|e| format!("No pude enviar el pedido: {e}"))?;
    let inicio = Instant::now();
    let mut crudo = Vec::new();
    let mut trozo = [0u8; 8192];
    loop {
        if inicio.elapsed() > PLAZO_TOTAL {
            return Err("La API tardó demasiado.".into());
        }
        match s.read(&mut trozo) {
            Ok(0) => break,
            Ok(n) => {
                crudo.extend_from_slice(&trozo[..n]);
                if crudo.len() > TOPE_RESPUESTA {
                    return Err("La respuesta es demasiado grande.".into());
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err("La API no contestó a tiempo.".into())
            }
            Err(e) => return Err(format!("Se cortó la conexión: {e}")),
        }
    }
    let (estado, via, cuerpo) = cuerpo_http(&crudo)?;
    let cuerpo = String::from_utf8_lossy(&cuerpo).to_string();
    match estado {
        200 => texto_de_respuesta(&cuerpo).map(|texto| Respuesta { texto, via }),
        401 | 403 => Err("La API rechazó la clave. Revisala con «api configurar».".into()),
        429 => Err("La API está al límite de uso. Probá en un rato.".into()),
        c => Err(match texto_de_respuesta(&cuerpo) {
            Err(m) => format!("La API devolvió {c}: {m}"),
            Ok(_) => format!("La API devolvió {c}."),
        }),
    }
}

// ---------------------------------------------------------------- Preguntas

pub const SISTEMA_CHARLA: &str = "Sos Velin Pal, un asistente de escritorio en español rioplatense (voseo): amable, directo y breve (máximo 4 líneas), en texto plano. Podés charlar de cualquier tema. Desde esta charla no tenés acceso a la computadora del usuario: si te pide hacer algo en su PC, decile que lo escriba como pedido (por ejemplo «andá a descargas», «anotá comprar pan», «abrí paint»).";

pub const SISTEMA_PREGUNTA: &str =
    "Sos Velin Pal, un asistente de escritorio. Respondé en español rioplatense, \
     claro y breve (como máximo 8 líneas), en texto plano sin markdown. Si no sabés algo, decilo.";

// ---------------------------------------------------------------- Proyectos

pub const SISTEMA_PROYECTO: &str = "Sos un generador de proyectos pequeños. Respondé ÚNICAMENTE con un objeto JSON, \
sin texto antes ni después y sin bloques de código, con esta forma exacta: \
{\"nombre\":\"nombre-corto-de-la-carpeta\",\"archivos\":[{\"ruta\":\"index.html\",\"contenido\":\"...\"}]}. \
Reglas: máximo 12 archivos; rutas relativas con barras /, sin '..', sin rutas absolutas; \
sin ejecutables ni scripts de instalación; código simple, comentado en español y que funcione tal cual; \
incluí un README.md corto que explique cómo usarlo.";

const MAX_ARCHIVOS: usize = 12;
const MAX_ARCHIVO: usize = 200_000;
const MAX_TOTAL: usize = 1_000_000;
const PROHIBIDAS: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "vbe", "wsf", "wsh", "hta", "cpl",
    "reg", "lnk", "dll", "sys", "jar", "url", "desktop", "appimage", "pif", "gadget",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Proyecto {
    pub nombre: String,
    pub archivos: Vec<(String, String)>,
}

fn nombre_de_pieza(p: &str) -> bool {
    crate::acciones::nombre_valido(p)
}

/// Valida una ruta relativa que propuso la API. Devuelve las piezas.
pub fn ruta_segura(ruta: &str) -> Option<Vec<String>> {
    if ruta.contains('\\') || ruta.starts_with('/') || ruta.contains(':') {
        return None;
    }
    let piezas: Vec<String> = ruta.split('/').map(str::to_string).collect();
    if piezas.is_empty() || piezas.len() > 4 || !piezas.iter().all(|p| nombre_de_pieza(p)) {
        return None;
    }
    let ultima = piezas.last()?;
    let ext = ultima
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    if PROHIBIDAS.contains(&ext.as_str()) {
        return None;
    }
    Some(piezas)
}

/// Nombre de carpeta a partir de lo que propuso la API.
pub fn limpiar_nombre(n: &str) -> String {
    let mut s: String = n
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s: String = s.trim_matches('-').chars().take(40).collect();
    if s.is_empty() {
        "proyecto".into()
    } else {
        s
    }
}

pub fn leer_proyecto(texto: &str) -> Result<Proyecto, String> {
    let ini = texto.find('{').ok_or("La API no devolvió un proyecto.")?;
    let fin = texto.rfind('}').ok_or("La API no devolvió un proyecto.")?;
    let j = json::leer(&texto[ini..=fin]).ok_or("El proyecto vino en un formato roto.")?;
    let Some(Json::Lista(lista)) = j.campo("archivos") else {
        return Err("El proyecto no trae archivos.".into());
    };
    if lista.is_empty() || lista.len() > MAX_ARCHIVOS {
        return Err(format!(
            "El proyecto trae {} archivos (acepto de 1 a {MAX_ARCHIVOS}).",
            lista.len()
        ));
    }
    let mut archivos: Vec<(String, String)> = Vec::new();
    let mut total = 0;
    for a in lista {
        let ruta = a
            .campo("ruta")
            .and_then(Json::texto)
            .ok_or("Un archivo viene sin ruta.")?;
        let contenido = a
            .campo("contenido")
            .and_then(Json::texto)
            .ok_or("Un archivo viene sin contenido.")?;
        if ruta_segura(ruta).is_none() {
            return Err(format!(
                "Descarté el proyecto: la ruta «{ruta}» no es segura."
            ));
        }
        if contenido.len() > MAX_ARCHIVO {
            return Err(format!("El archivo «{ruta}» es demasiado grande."));
        }
        if archivos.iter().any(|(r, _)| r.eq_ignore_ascii_case(ruta)) {
            return Err(format!("El archivo «{ruta}» viene repetido."));
        }
        total += contenido.len();
        archivos.push((ruta.to_string(), contenido.to_string()));
    }
    if total > MAX_TOTAL {
        return Err("El proyecto es demasiado grande.".into());
    }
    let nombre = limpiar_nombre(j.campo("nombre").and_then(Json::texto).unwrap_or(""));
    Ok(Proyecto { nombre, archivos })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_redes_propias() {
        assert!(destino("http://localhost:3001").is_ok());
        assert!(destino("http://127.0.0.1:3001/").is_ok());
        assert!(destino("http://192.168.1.20:3001").is_ok());
        assert!(destino("http://172.20.0.5").is_ok());
        assert!(destino("https://localhost:3001").is_err());
        assert!(destino("http://ejemplo.com").is_err());
        assert!(destino("http://8.8.8.8:80").is_err());
        assert!(destino("http://172.32.0.1").is_err());
        assert!(destino("http://localhost:3001/v1").is_err());
        assert!(destino("localhost:3001").is_err());
        assert!(destino("http://localhost:abc").is_err());
        assert_eq!(
            destino("http://localhost:3001").unwrap(),
            Destino {
                host: "localhost".into(),
                puerto: 3001
            }
        );
    }

    #[test]
    fn config_la_ultima_manda() {
        let c = interpretar_config(
            "url=http://localhost:3001\nclave=freellmapi-abc\nurl=http://localhost:4000\nclave=freellmapi-xyz\n",
        )
        .unwrap();
        assert_eq!(c.url, "http://localhost:4000");
        assert_eq!(c.clave, "freellmapi-xyz");
        assert!(interpretar_config("url=http://localhost:3001\nclave=a\napagada\n").is_none());
        assert!(interpretar_config("url=http://ejemplo.com\nclave=abc\n").is_none());
        assert!(!clave_valida("con espacio"));
        assert!(!clave_valida("a\r\nX: y"));
    }

    #[test]
    fn lee_respuestas_http() {
        let cuerpo = r#"{"choices":[{"message":{"content":" Hola \n"}}]}"#;
        let normal = format!(
            "HTTP/1.1 200 OK\r\nX-Routed-Via: groq/llama\r\nContent-Length: {}\r\n\r\n{cuerpo}",
            cuerpo.len()
        );
        let (e, via, c) = cuerpo_http(normal.as_bytes()).unwrap();
        assert_eq!((e, via.as_deref()), (200, Some("groq/llama")));
        assert_eq!(
            texto_de_respuesta(&String::from_utf8(c).unwrap()).unwrap(),
            "Hola"
        );

        let (a, b) = cuerpo.split_at(10);
        let trozos = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
            a.len(),
            b.len()
        );
        let (_, _, c) = cuerpo_http(trozos.as_bytes()).unwrap();
        assert_eq!(c, cuerpo.as_bytes());
        assert!(cuerpo_http(b"HTTP/1.1 200 OK").is_err());
        assert_eq!(sin_razonamiento("<think>hmm</think>\nHola"), "Hola");
        assert_eq!(sin_razonamiento("Hola <think>sin cierre"), "Hola");
        assert!(texto_de_respuesta(r#"{"error":{"message":"sin cupo"}}"#).is_err());
    }

    #[test]
    fn el_pedido_es_json_valido() {
        let p = pedido_json("sis \"x\"", "hola\nmundo", 300);
        let j = json::leer(&p).unwrap();
        assert_eq!(j.campo("model").and_then(Json::texto), Some("auto:smart"));
        assert_eq!(
            j.campo("messages")
                .and_then(|m| m.elemento(1))
                .and_then(|m| m.campo("content"))
                .and_then(Json::texto),
            Some("hola\nmundo")
        );
    }

    #[test]
    fn rutas_seguras() {
        assert!(ruta_segura("index.html").is_some());
        assert!(ruta_segura("src/main.py").is_some());
        for mala in [
            "../x",
            "/etc/passwd",
            "a/../b",
            "C:/x",
            "a\\b",
            "setup.exe",
            "run.bat",
            "a/.git",
            "",
            "a//b",
            "con.txt",
            "a/b/c/d/e.txt",
        ] {
            assert!(ruta_segura(mala).is_none(), "{mala}");
        }
    }

    #[test]
    fn lee_proyectos_aunque_vengan_con_vallas() {
        let t = "```json\n{\"nombre\":\"Mi Página!\",\"archivos\":[{\"ruta\":\"index.html\",\"contenido\":\"<h1>hola</h1>\"},{\"ruta\":\"css/estilo.css\",\"contenido\":\"h1{}\"}]}\n```";
        let p = leer_proyecto(t).unwrap();
        assert_eq!(p.nombre, "Mi-Página");
        assert_eq!(p.archivos.len(), 2);
        assert!(leer_proyecto("nada").is_err());
        assert!(leer_proyecto(r#"{"archivos":[{"ruta":"../x","contenido":""}]}"#).is_err());
        assert!(leer_proyecto(r#"{"archivos":[{"ruta":"a.exe","contenido":""}]}"#).is_err());
        assert!(leer_proyecto(r#"{"archivos":[]}"#).is_err());
        assert!(leer_proyecto(
            r#"{"archivos":[{"ruta":"a.txt","contenido":""},{"ruta":"A.TXT","contenido":""}]}"#
        )
        .is_err());
        assert_eq!(limpiar_nombre("../../x"), "x");
        assert_eq!(limpiar_nombre("???"), "proyecto");
    }
}
