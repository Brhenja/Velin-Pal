//! Voz: Velin Pal puede decir sus respuestas con el sintetizador `voz`
//! (https://github.com/Brhenja/voz, un programa aparte que arma frases con tus sílabas grabadas).
//!
//! Seguridad: se ejecuta únicamente el `voz.exe` que el usuario eligió con «voz configurar»,
//! sin intérprete de comandos y con un solo argumento de texto (`voz hablar "<texto>"`).
//! El texto se limpia antes (sin controles ni «.wav») y nunca puede ser una opción ni una ruta
//! de salida. La configuración queda en `voz.txt` (la última línea de cada dato manda).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(windows)]
const EJECUTABLE: &str = "voz.exe";
#[cfg(not(windows))]
const EJECUTABLE: &str = "voz";

const MAX_TEXTO: usize = 300;
const MAX_EN_COLA: usize = 4;
const PLAZO_FRASE: Duration = Duration::from_secs(60);

static COLA: Mutex<Option<Sender<String>>> = Mutex::new(None);
static PENDIENTES: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub exe: PathBuf,
    pub carpeta: PathBuf,
    pub activa: bool,
}

fn ruta_config() -> Option<PathBuf> {
    crate::archivo_datos("voz.txt")
}

pub fn interpretar_config(texto: &str) -> Option<Config> {
    let (mut exe, mut carpeta, mut activa) = (None, None, false);
    for l in texto.lines() {
        if let Some(v) = l.strip_prefix("exe=") {
            exe = Some(PathBuf::from(v.trim()));
        } else if let Some(v) = l.strip_prefix("carpeta=") {
            carpeta = Some(PathBuf::from(v.trim()));
        } else if l.trim() == "activa" {
            activa = true;
        } else if l.trim() == "apagada" {
            activa = false;
        }
    }
    Some(Config {
        exe: exe?,
        carpeta: carpeta?,
        activa,
    })
}

pub fn leer_config() -> Option<Config> {
    interpretar_config(&fs::read_to_string(ruta_config()?).ok()?)
}

fn agregar(lineas: &[String]) -> Result<(), String> {
    let ruta = ruta_config().ok_or("No encuentro dónde guardar los datos.")?;
    if let Some(d) = ruta.parent() {
        let _ = fs::create_dir_all(d);
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
        .map_err(|e| format!("No pude guardar la configuración: {e}"))?;
    for l in lineas {
        writeln!(f, "{l}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn guardar(c: &Config) -> Result<(), String> {
    agregar(&[
        format!("exe={}", c.exe.display()),
        format!("carpeta={}", c.carpeta.display()),
        if c.activa { "activa" } else { "apagada" }.to_string(),
    ])
}

pub fn marcar_activa(activa: bool) -> Result<(), String> {
    agregar(&[if activa { "activa" } else { "apagada" }.to_string()])
}

fn tiene_banco(c: &Path) -> bool {
    fs::read_dir(c.join("banco")).is_ok_and(|mut d| {
        d.any(|e| {
            e.is_ok_and(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("wav"))
            })
        })
    })
}

/// A partir de lo que escribió el usuario (carpeta del proyecto, carpeta `dist` o el propio
/// ejecutable) encuentra el ejecutable y la carpeta que tiene el `banco` de grabaciones.
pub fn localizar(entrada: &Path) -> Result<(PathBuf, PathBuf), String> {
    let mut exes: Vec<PathBuf> = Vec::new();
    let mut bases: Vec<PathBuf> = Vec::new();
    if entrada.is_file() {
        let nombre = entrada.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !nombre.eq_ignore_ascii_case(EJECUTABLE) {
            return Err(format!(
                "Ese archivo no se llama {EJECUTABLE}: solo ejecuto el programa de voz."
            ));
        }
        exes.push(entrada.to_path_buf());
        if let Some(p) = entrada.parent() {
            bases.push(p.to_path_buf());
            if let Some(pp) = p.parent() {
                bases.push(pp.to_path_buf());
            }
        }
    } else if entrada.is_dir() {
        for sub in ["", "dist", "target/release"] {
            exes.push(entrada.join(sub).join(EJECUTABLE));
        }
        bases.push(entrada.to_path_buf());
        if let Some(p) = entrada.parent() {
            bases.push(p.to_path_buf());
        }
    } else {
        return Err("Esa ruta no existe.".into());
    }
    let exe = exes.into_iter().find(|e| e.is_file()).ok_or_else(|| {
        format!("No encuentro {EJECUTABLE} ahí (probé en la carpeta, dist y target/release).")
    })?;
    if let Some(p) = exe.parent() {
        bases.push(p.to_path_buf());
        if let Some(pp) = p.parent() {
            bases.push(pp.to_path_buf());
        }
    }
    let carpeta = bases.into_iter().find(|b| tiene_banco(b)).ok_or(
        "No encuentro la carpeta «banco» con grabaciones (.wav). Grabá antes con «voz grabar».",
    )?;
    Ok((exe, carpeta))
}

// ------------------------------------------------------------------ Texto

const UNIDADES: [&str; 30] = [
    "cero",
    "uno",
    "dos",
    "tres",
    "cuatro",
    "cinco",
    "seis",
    "siete",
    "ocho",
    "nueve",
    "diez",
    "once",
    "doce",
    "trece",
    "catorce",
    "quince",
    "dieciséis",
    "diecisiete",
    "dieciocho",
    "diecinueve",
    "veinte",
    "veintiuno",
    "veintidós",
    "veintitrés",
    "veinticuatro",
    "veinticinco",
    "veintiséis",
    "veintisiete",
    "veintiocho",
    "veintinueve",
];
const DECENAS: [&str; 10] = [
    "",
    "",
    "",
    "treinta",
    "cuarenta",
    "cincuenta",
    "sesenta",
    "setenta",
    "ochenta",
    "noventa",
];
const CENTENAS: [&str; 10] = [
    "",
    "ciento",
    "doscientos",
    "trescientos",
    "cuatrocientos",
    "quinientos",
    "seiscientos",
    "setecientos",
    "ochocientos",
    "novecientos",
];

/// Un número entero en palabras (hasta 999 999 999), porque el sintetizador no lee dígitos.
pub fn a_letras(n: u64) -> String {
    match n {
        0..=29 => UNIDADES[n as usize].to_string(),
        30..=99 => {
            let d = DECENAS[(n / 10) as usize];
            if n.is_multiple_of(10) {
                d.to_string()
            } else {
                format!("{d} y {}", UNIDADES[(n % 10) as usize])
            }
        }
        100 => "cien".to_string(),
        101..=999 => {
            let r = n % 100;
            let c = CENTENAS[(n / 100) as usize];
            if r == 0 {
                c.to_string()
            } else {
                format!("{c} {}", a_letras(r))
            }
        }
        1000..=999_999 => {
            let (m, r) = (n / 1000, n % 1000);
            let mil = if m == 1 {
                "mil".to_string()
            } else {
                format!("{} mil", a_letras(m))
            };
            if r == 0 {
                mil
            } else {
                format!("{mil} {}", a_letras(r))
            }
        }
        1_000_000..=999_999_999 => {
            let (m, r) = (n / 1_000_000, n % 1_000_000);
            let mill = if m == 1 {
                "un millón".to_string()
            } else {
                format!("{} millones", a_letras(m))
            };
            if r == 0 {
                mill
            } else {
                format!("{mill} {}", a_letras(r))
            }
        }
        _ => n
            .to_string()
            .chars()
            .map(|c| a_letras(c as u64 - 48))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Deja el texto listo para el sintetizador: sin controles ni símbolos raros, con los
/// números en palabras, con un largo razonable y sin forma de pasar por opción ni por ruta.
pub fn limpiar(texto: &str) -> String {
    let mut sal = String::new();
    let mut num = String::new();
    let vaciar = |sal: &mut String, num: &mut String| {
        if !num.is_empty() {
            match num.parse::<u64>() {
                Ok(n) => sal.push_str(&a_letras(n)),
                Err(_) => sal.push(' '),
            }
            num.clear();
        }
    };
    for c in texto.chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        vaciar(&mut sal, &mut num);
        if c.is_alphabetic() || matches!(c, ',' | '.' | '?' | '!' | '¿' | '¡') {
            sal.push(c);
        } else {
            sal.push(' ');
        }
    }
    vaciar(&mut sal, &mut num);
    let mut limpio = sal.split_whitespace().collect::<Vec<_>>().join(" ");
    // Una frase con extensión .wav se tomaría como archivo de salida: se cambia por un espacio.
    while let Some(p) = limpio.to_lowercase().find(".wav") {
        limpio.replace_range(p..p + 4, " ");
    }
    let limpio: String = limpio
        .trim_start_matches(['-', '.', ','])
        .chars()
        .take(MAX_TEXTO)
        .collect();
    limpio.trim().to_string()
}

/// ¿Vale la pena decir esta línea en voz alta? Se saltea listados, rutas y cifras sueltas.
pub fn apta(linea: &str) -> bool {
    let t = linea.trim();
    if t.chars().count() < 3 || t.chars().count() > 220 || linea.starts_with([' ', '\t']) {
        return false;
    }
    if t.contains(['\\', '/', '|', '«', '»', '=']) || t.contains("http") || t.contains("(s/n)") {
        return false;
    }
    let letras = t.chars().filter(|c| c.is_alphabetic()).count();
    let digitos = t.chars().filter(char::is_ascii_digit).count();
    letras >= 3 && digitos <= letras / 2
}

// ------------------------------------------------------------------ Ejecución

fn comando(exe: &Path, carpeta: &Path, texto: &str) -> Command {
    let mut c = Command::new(exe);
    c.arg("hablar").arg(texto).current_dir(carpeta);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn decir_y_esperar(c: &Config, texto: &str) {
    let Ok(mut hijo) = comando(&c.exe, &c.carpeta, texto)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let inicio = Instant::now();
    loop {
        match hijo.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) if inicio.elapsed() > PLAZO_FRASE => {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Enciende la voz: un hilo dice las frases de a una, en orden.
pub fn encender(c: Config) {
    let (tx, rx) = channel::<String>();
    if let Ok(mut g) = COLA.lock() {
        *g = Some(tx);
    }
    std::thread::spawn(move || {
        while let Ok(t) = rx.recv() {
            decir_y_esperar(&c, &t);
            PENDIENTES.fetch_sub(1, Ordering::SeqCst);
        }
    });
}

pub fn apagar() {
    if let Ok(mut g) = COLA.lock() {
        *g = None;
    }
}

pub fn encendida() -> bool {
    COLA.lock().is_ok_and(|g| g.is_some())
}

/// Dice una línea si la voz está encendida y la línea es apta. Si hay demasiado en cola, la descarta.
pub fn decir(linea: &str) {
    if !apta(linea) {
        return;
    }
    decir_siempre(linea);
}

pub fn decir_siempre(texto: &str) {
    let t = limpiar(texto);
    if t.is_empty() || PENDIENTES.load(Ordering::SeqCst) >= MAX_EN_COLA {
        return;
    }
    if let Ok(g) = COLA.lock() {
        if let Some(tx) = g.as_ref() {
            PENDIENTES.fetch_add(1, Ordering::SeqCst);
            if tx.send(t).is_err() {
                PENDIENTES.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}

/// Espera (hasta `max`) a que termine de hablar, para que la despedida se escuche.
pub fn esperar_fin(max: Duration) {
    let inicio = Instant::now();
    while PENDIENTES.load(Ordering::SeqCst) > 0 && inicio.elapsed() < max {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Prueba la voz en el momento y devuelve lo que contó el sintetizador (por ejemplo, unidades que faltan).
pub fn probar(c: &Config, texto: &str) -> Result<String, String> {
    let t = limpiar(texto);
    let salida = comando(&c.exe, &c.carpeta, &t)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("No pude ejecutar el sintetizador: {e}"))?;
    let mut cuenta = String::from_utf8_lossy(&salida.stdout).trim().to_string();
    let err = String::from_utf8_lossy(&salida.stderr).trim().to_string();
    if !err.is_empty() {
        cuenta = format!("{cuenta}\n{err}").trim().to_string();
    }
    if salida.status.success() {
        Ok(cuenta)
    } else {
        Err(if cuenta.is_empty() {
            "El sintetizador terminó con error.".into()
        } else {
            cuenta
        })
    }
}

// ------------------------------------------------------------------ Comandos

use crate::Pal;
use std::io::{self, BufRead};

/// Si hay una configuración activa y el programa sigue donde estaba, enciende la voz.
pub fn encender_si_corresponde() {
    if let Some(c) = leer_config() {
        if c.activa && c.exe.is_file() && c.carpeta.is_dir() {
            encender(c);
        }
    }
}

impl<E: BufRead, S: Write> Pal<E, S> {
    pub fn voz_comando(&mut self, resto: &str, original: &str) -> io::Result<()> {
        let (orden, arg) = resto.split_once(' ').unwrap_or((resto, ""));
        let arg_original = original
            .trim()
            .split_once(' ')
            .map_or("", |p| p.1)
            .trim()
            .split_once(' ')
            .map_or("", |p| p.1)
            .trim();
        match orden {
            "" | "estado" => match leer_config() {
                Some(c) => self.decir(&format!(
                    "Voz: {}. Programa: {}. «voz probar» la prueba, «voz apagar» la apaga, «voz decir hola» dice una frase.",
                    if encendida() { "encendida" } else if c.activa { "configurada (se enciende al abrir)" } else { "apagada" },
                    c.exe.display()
                )),
                None => self.decir(
                    "Con tu sintetizador «voz» (https://github.com/Brhenja/voz) puedo decir mis respuestas en voz alta.\n\
                     Escribí «voz configurar C:\\ruta\\de\\voz»: la carpeta donde está voz.exe o su carpeta dist. Tiene que haber una carpeta «banco» con tus grabaciones al lado.",
                ),
            },
            "configurar" if arg.is_empty() => self.decir(
                "Decime dónde está: «voz configurar C:\\ruta\\de\\voz» (la carpeta del proyecto, su carpeta dist, o el voz.exe).",
            ),
            "configurar" => {
                let ruta = PathBuf::from(arg_original.trim_matches('"'));
                match localizar(&ruta) {
                    Ok((exe, carpeta)) => {
                        let c = Config { exe, carpeta, activa: true };
                        if !self.si(&format!(
                            "Voy a usar {} (banco en {}). Solo voy a ejecutar ese programa, con el texto como único dato. ¿Está bien? (s/n) ",
                            c.exe.display(),
                            c.carpeta.display()
                        ))? {
                            return self.decir("Bueno, no lo configuro.");
                        }
                        match guardar(&c) {
                            Ok(()) => {
                                apagar();
                                encender(c.clone());
                                crate::hacer::registrar("voz", &format!("configurada {}", c.exe.display()), "ok");
                                self.decir("Listo, ya hablo. «voz probar» para escuchar cómo suena, «voz apagar» para callarme.")
                            }
                            Err(e) => self.decir(&e),
                        }
                    }
                    Err(e) => self.decir(&e),
                }
            }
            "activar" | "encender" | "on" | "prender" => match leer_config() {
                Some(c) if c.exe.is_file() => {
                    let _ = marcar_activa(true);
                    apagar();
                    encender(Config { activa: true, ..c });
                    self.decir("Voz encendida.")
                }
                Some(_) => self.decir("El programa de voz ya no está donde lo configuraste. Usá «voz configurar» de nuevo."),
                None => self.voz_comando("", original),
            },
            "apagar" | "off" | "apagada" | "callate" | "silencio" => {
                apagar();
                let _ = marcar_activa(false);
                self.decir("Voz apagada. Vuelvo a escribir nomás.")
            }
            "probar" | "test" => match leer_config() {
                Some(c) => {
                    self.decir("Probando… (si no se escucha nada, revisá el volumen y «voz decir hola»)")?;
                    match probar(&c, "Hola, soy Velin Pal. ¿Cómo andás?") {
                        Ok(cuenta) if cuenta.is_empty() => self.decir("Listo, se tendría que haber escuchado."),
                        Ok(cuenta) => self.decir(&format!("Se dijo, pero el sintetizador avisa:\n{cuenta}")),
                        Err(e) => self.decir(&format!("Falló: {e}")),
                    }
                }
                None => self.voz_comando("", original),
            },
            "decir" | "deci" | "habla" | "hablar" if !arg.is_empty() => {
                if !encendida() {
                    return self.decir("La voz está apagada: «voz activar».");
                }
                decir_siempre(arg_original);
                Ok(())
            }
            _ => self.decir("Con «voz»: configurar, activar, apagar, probar o decir <frase>."),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn numeros_en_palabras() {
        assert_eq!(a_letras(0), "cero");
        assert_eq!(a_letras(21), "veintiuno");
        assert_eq!(a_letras(45), "cuarenta y cinco");
        assert_eq!(a_letras(100), "cien");
        assert_eq!(a_letras(115), "ciento quince");
        assert_eq!(a_letras(1000), "mil");
        assert_eq!(a_letras(2026), "dos mil veintiséis");
        assert_eq!(a_letras(1_500_000), "un millón quinientos mil");
    }

    #[test]
    fn limpia_el_texto() {
        assert_eq!(limpiar("Tenés 3 notas"), "Tenés tres notas");
        assert_eq!(limpiar("  hola\n\tche  "), "hola che");
        assert_eq!(limpiar("--salida"), "salida");
        assert!(!limpiar("mirá esto.wav").to_lowercase().contains(".wav"));
        assert_eq!(limpiar("a;b&c|d"), "a b c d");
        assert!(limpiar(&"a ".repeat(500)).chars().count() <= MAX_TEXTO);
    }

    #[test]
    fn elige_que_decir() {
        assert!(apta("Listo, la nota quedó guardada."));
        assert!(!apta("  1) 2,9 MB  /tmp/w6/grande.bin"));
        assert!(!apta("Ahora estás en C:\\Users\\Usuario"));
        assert!(!apta("¿Activo? (s/n) "));
        assert!(!apta("42"));
    }

    #[test]
    fn configuracion_la_ultima_manda() {
        let c = interpretar_config("exe=/a/voz\ncarpeta=/a\nactiva\napagada\n").unwrap();
        assert!(!c.activa);
        let c =
            interpretar_config("exe=/a/voz\ncarpeta=/a\napagada\nexe=/b/voz\nactiva\n").unwrap();
        assert!(c.activa && c.exe == Path::new("/b/voz"));
        assert!(interpretar_config("activa").is_none());
    }

    #[test]
    fn localiza_el_programa() {
        let d = std::env::temp_dir().join(format!("vp-voz-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("dist")).unwrap();
        fs::create_dir_all(d.join("banco")).unwrap();
        fs::write(d.join("dist").join(EJECUTABLE), "x").unwrap();
        assert!(localizar(&d).is_err()); // banco vacío
        fs::write(d.join("banco").join("a.wav"), "x").unwrap();
        let (exe, car) = localizar(&d).unwrap();
        assert!(exe.ends_with(EJECUTABLE) && car == d);
        let (_, car) = localizar(&d.join("dist").join(EJECUTABLE)).unwrap();
        assert_eq!(car, d);
        fs::write(d.join("otro.exe"), "x").unwrap();
        assert!(localizar(&d.join("otro.exe")).is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
