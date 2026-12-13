//! Velin Pal: entiende pedidos con reglas y, cuando no alcanzan, con una red
//! neuronal propia que aprende de las correcciones.

mod acciones;
mod apps;
mod buscar;
mod calculo;
mod cerebro;
mod charla;
mod corrector;
mod hacer;
mod hechos;
mod lenguaje;
mod modelo;
mod orden;
mod ordenar;
mod plan;
mod plataforma;
mod sintonia;
mod verdad;
mod wikipedia;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use cerebro::{Cerebro, Intencion};
use lenguaje::Lenguaje;
use orden::{normalizar, Carpeta, Orden, Tipo};
use wikipedia::Wikipedia;

/// Puntaje mínimo de un artículo para contestar con él una pregunta que no era
/// claramente de Wikipedia (los buenos pasan de 40; los casuales, de 10 a 20).
const UMBRAL_WIKIPEDIA: f32 = 40.0;

/// Por debajo de esta seguridad, o con poca ventaja sobre la segunda opción,
/// pregunta en vez de proponer.
const SEGURIDAD_MINIMA: f32 = 0.45;
const VENTAJA_MINIMA: f32 = 0.15;

/// Extensiones que no se ejecutan desde un resultado de búsqueda.
const EJECUTABLES: &[&str] = &[
    "exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsh", "hta", "cpl",
    "reg", "lnk", "url", "desktop", "sh", "jar", "appimage",
];

fn main() -> ExitCode {
    let inicio = Instant::now();
    let argumentos: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if let Some(codigo) = sintonia::correr(&argumentos) {
        return codigo;
    }
    if let Some(codigo) = herramientas_lenguaje(&argumentos) {
        return codigo;
    }
    let memoria = plataforma::carpeta_datos().map(|c| c.join("aprendido.txt"));
    let mut pal = Pal {
        cerebro: Cerebro::nuevo(memoria),
        inicio,
        entrada: io::stdin().lock(),
        salida: io::stdout(),
        conversando: argumentos.is_empty(),
        ultima: None,
        ultimos: Vec::new(),
        ultima_orden: None,
        wiki: None,
        lenguaje: None,
        sesion: None,
        ultimo_saber: false,
        ultimo_articulo: None,
        ultima_identidad: None,
        cwd: Pal::<io::StdinLock<'static>, io::Stdout>::carpeta_inicial(),
        charla_ia: std::env::var_os("VELIN_CHARLA").is_some(),
    };

    let resultado = if pal.conversando {
        pal.conversar()
    } else {
        pal.atender(&argumentos.join(" "))
    };

    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        // Si se corta la salida (por ejemplo, al usar `| head`), no es un error.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "Error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Empieza con una palabra de pregunta y tiene al menos tres palabras.
fn es_pregunta_factual(texto: &str) -> bool {
    let n = normalizar(texto);
    let p: Vec<&str> = n.split_whitespace().collect();
    p.len() >= 3
        && matches!(
            p[0].trim_start_matches('¿'),
            "que"
                | "quien"
                | "quienes"
                | "cual"
                | "cuales"
                | "cuando"
                | "donde"
                | "como"
                | "porque"
                | "por"
                | "cuanto"
                | "cuantos"
                | "cuantas"
                | "para"
        )
}

/// El comienzo de un texto, cortado en un punto si se puede.
fn resumen_corto(texto: &str, maximo: usize) -> String {
    if texto.chars().count() <= maximo {
        return texto.to_string();
    }
    let corte: String = texto.chars().take(maximo).collect();
    match corte.rfind(". ") {
        Some(i) if i > maximo / 3 => corte[..=i].to_string(),
        _ => format!("{corte}…"),
    }
}

/// Comandos para verificar el motor de lenguaje contra la referencia (los usa el CI):
///   lm-ids <lenguaje.bin> <texto>             → ids de tokens separados por coma
///   lm-voraz <lenguaje.bin> <sistema> <pregunta> <n> → respuesta sin azar ni penalización
fn herramientas_lenguaje(a: &[String]) -> Option<ExitCode> {
    let comando = a.first()?.as_str();
    if !matches!(comando, "lm-ids" | "lm-voraz") || a.len() < 3 {
        return None;
    }
    let modelo = match Lenguaje::abrir(Path::new(&a[1])) {
        Ok(mut m) => {
            // Para comparar con la referencia se usan las cuentas sin pérdida.
            let exacto = std::env::var_os("VELIN_EXACTO").is_some();
            m.exacto(exacto);
            m.completo(exacto);
            m
        }
        Err(e) => {
            eprintln!("No pude abrir {}: {e}", a[1]);
            return Some(ExitCode::FAILURE);
        }
    };
    if comando == "lm-ids" {
        let ids: Vec<String> = modelo.codificar(&a[2]).iter().map(u32::to_string).collect();
        println!("{}", ids.join(","));
    } else if a.len() == 5 {
        let n = a[4].parse().unwrap_or(16);
        let mut salida = io::stdout();
        let _ = modelo.responder(&a[2], &a[3], n, 1.0, &mut |t| {
            let _ = write!(salida, "{t}");
        });
        println!();
    }
    Some(ExitCode::SUCCESS)
}

/// `lenguaje.bin` en la carpeta de datos o al lado del programa.
fn ruta_lenguaje() -> Option<PathBuf> {
    // `lenguaje-q4.bin` (4 bits) pesa casi la mitad y lee menos memoria; se usa si es
    // el único, o si se pide con la variable VELIN_Q4=1.
    let nombres: [&str; 2] = if std::env::var_os("VELIN_Q4").is_some() {
        ["lenguaje-q4.bin", "lenguaje.bin"]
    } else {
        ["lenguaje.bin", "lenguaje-q4.bin"]
    };
    let exe = std::env::current_exe().ok();
    nombres.iter().find_map(|n| {
        let al_lado = exe.as_ref().and_then(|e| e.parent().map(|c| c.join(n)));
        [archivo_datos(n), al_lado]
            .into_iter()
            .flatten()
            .find(|r| r.is_file())
    })
}

/// `wikipedia.bin` en la carpeta de datos o al lado del programa.
fn ruta_wikipedia() -> Option<PathBuf> {
    let al_lado = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|c| c.join("wikipedia.bin")));
    [archivo_datos("wikipedia.bin"), al_lado]
        .into_iter()
        .flatten()
        .find(|r| r.is_file())
}

fn archivo_datos(nombre: &str) -> Option<PathBuf> {
    plataforma::carpeta_datos().map(|c| c.join(nombre))
}

struct Pal<E: BufRead, S: Write> {
    cerebro: Cerebro,
    inicio: Instant,
    entrada: E,
    salida: S,
    /// Falso si se pasó una sola orden por argumento: ahí no se pregunta nada.
    conversando: bool,
    /// Última frase que quedó en manos de la red, para «corregir».
    ultima: Option<String>,
    /// Resultados de la última búsqueda, para «abrí el segundo».
    ultimos: Vec<PathBuf>,
    /// Lo último que se hizo, para «de nuevo» y «y el escritorio?».
    ultima_orden: Option<Orden>,
    /// Se abre la primera vez que hace falta.
    wiki: Option<Wikipedia>,
    /// El modelo de lenguaje, si está `lenguaje.bin`; se carga la primera vez.
    lenguaje: Option<Lenguaje>,
    /// La charla en curso con el modelo (lo que ya leyó no se repite).
    sesion: Option<lenguaje::Sesion>,
    /// La última respuesta vino de Wikipedia: las preguntas cortas siguen ese tema.
    ultimo_saber: bool,
    /// Título y comienzo del último artículo de Wikipedia con el que se respondió.
    ultimo_articulo: Option<(String, String)>,
    /// Lo último que dije sobre qué soy (para «¿seguro?»).
    ultima_identidad: Option<&'static str>,
    /// La carpeta en la que está la sesión («andá a descargas»).
    cwd: PathBuf,
    /// Con `true` el modelo de lenguaje también charla y redacta; con `false` solo
    /// interpreta pedidos raros (con confirmación). Por defecto, `false`.
    charla_ia: bool,
}

impl<E: BufRead, S: Write> Pal<E, S> {
    fn decir(&mut self, texto: &str) -> io::Result<()> {
        writeln!(self.salida, "{texto}")
    }

    /// `None` si se cerró la entrada.
    fn preguntar(&mut self, aviso: &str) -> io::Result<Option<String>> {
        write!(self.salida, "{aviso}")?;
        self.salida.flush()?;
        let mut linea = Vec::new();
        // Acá el proceso queda bloqueado esperando: no consume CPU.
        if self.entrada.read_until(b'\n', &mut linea)? == 0 {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&linea).trim().to_string()))
    }

    /// Pregunta s/n. Cualquier otra respuesta es «no».
    fn si(&mut self, aviso: &str) -> io::Result<bool> {
        let r = self.preguntar(aviso)?.map(|r| normalizar(&r));
        Ok(matches!(r.as_deref(), Some("s" | "si")))
    }

    fn conversar(&mut self) -> io::Result<()> {
        match charla::nombre() {
            Some(n) => self.decir(&format!(
                "Soy Velin Pal. Hola de nuevo, {n}. Pedime algo (o escribí «ayuda» o «salir»)."
            ))?,
            None => self.decir("Soy Velin Pal. Pedime algo (o escribí «ayuda» o «salir»).")?,
        }
        while let Some(texto) = self.preguntar("> ")? {
            if texto.is_empty() {
                continue;
            }
            if orden::interpretar(&texto) == Orden::Salir {
                self.decir("Chau.")?;
                break;
            }
            self.atender(&texto)?;
        }
        Ok(())
    }

    fn atender(&mut self, texto: &str) -> io::Result<()> {
        let normal = normalizar(texto.trim());
        let (primera, resto) = normal.split_once(' ').unwrap_or((&normal, ""));
        match primera {
            "pensa" if resto.is_empty() => {
                return self.decir("Poné una frase después: «pensa quiero dibujar».")
            }
            "pensa" => return self.mostrar_pensamiento(resto),
            "apps" => return self.listar(resto),
            "indexar" if resto.is_empty() => return self.indexar(),
            "aprendido" if resto.is_empty() => return self.aprendido(),
            "olvidar" if resto.is_empty() => return self.olvidar(None),
            "olvidar" if resto.parse::<usize>().is_ok() => {
                return self.olvidar(resto.parse().ok());
            }
            "wiki" | "wikipedia" if !resto.is_empty() => {
                return self.saber(resto, false, 0.0).map(|_| ())
            }
            "ia" | "charla" if !resto.is_empty() => {
                return self.charlar(texto.trim().split_once(' ').map_or("", |p| p.1))
            }
            "modo" if resto == "charla" || resto == "acciones" => {
                self.charla_ia = resto == "charla";
                return self.decir(if self.charla_ia {
                    "Modo charla: el modelo de lenguaje también conversa y redacta (más lento)."
                } else {
                    "Modo acciones: el modelo solo me ayuda a entender pedidos raros."
                });
            }
            "corregir" if resto.is_empty() => {
                return match self.ultima.clone() {
                    Some(frase) => self.ensenar(&frase),
                    None => self.decir("Todavía no hay nada que corregir."),
                }
            }
            _ => {}
        }
        if let Some(a) = acciones::interpretar(texto.trim(), &normal) {
            if self.accion(a)? {
                return Ok(());
            }
        }
        if let Some(respuesta) = calculo::responder(&normal) {
            return self.decir(&respuesta);
        }
        if self.presentarse(texto, &normal)? {
            return Ok(());
        }
        if let Some(r) = hechos::responder(texto.trim(), &normal) {
            return self.decir(&r);
        }
        if let Some(r) = verdad::identidad(&normal) {
            self.ultimo_saber = false;
            self.ultima_identidad = Some(r);
            return self.decir(r);
        }
        if let Some(r) = self
            .ultima_identidad
            .filter(|_| verdad::pide_confirmar(&normal))
        {
            return self.decir(&format!("Seguro. {r}"));
        }
        self.ultima_identidad = None;
        if let Some(pasos) = plan::armar(&normal) {
            return self.plan(pasos);
        }
        if let Some(orden) = self.seguimiento(&normal) {
            return self.ejecutar(orden);
        }
        match orden::interpretar(texto) {
            Orden::Desconocida => {
                // Quizá era un error de tipeo en una palabra conocida.
                if let Some(corregida) = corrector::corregir(&normal) {
                    let orden = orden::interpretar(&corregida);
                    if orden != Orden::Desconocida {
                        self.decir(&format!("(Entendí «{corregida}».)"))?;
                        return self.ejecutar(orden);
                    }
                }
                self.ultima = Some(texto.to_string());
                self.adivinar(texto)
            }
            orden => self.ejecutar(orden),
        }
    }

    /// Un pedido de varios pasos: se muestra el plan y se hace en orden.
    fn plan(&mut self, pasos: Vec<(String, Orden)>) -> io::Result<()> {
        self.decir(&format!("Entendí {} pasos:", pasos.len()))?;
        for (i, (texto, _)) in pasos.iter().enumerate() {
            self.decir(&format!("  {}. {texto}", i + 1))?;
        }
        for (i, (_, orden)) in pasos.into_iter().enumerate() {
            self.decir(&format!("Paso {}:", i + 1))?;
            self.ejecutar(orden)?;
        }
        Ok(())
    }

    /// «de nuevo», «y el escritorio?»: se apoya en lo último que se hizo.
    fn seguimiento(&self, normal: &str) -> Option<Orden> {
        let ultima = self.ultima_orden.as_ref()?;
        let normal = normal.trim().trim_end_matches('?').trim();
        if matches!(
            normal,
            "de nuevo"
                | "otra vez"
                | "repetilo"
                | "repeti"
                | "lo mismo"
                | "hacelo de nuevo"
                | "hacelo otra vez"
        ) {
            return Some(ultima.clone());
        }
        let resto = [
            "y ",
            "ahora ",
            "tambien ",
            "lo mismo con ",
            "hacelo con ",
            "con ",
        ]
        .iter()
        .find_map(|p| normal.strip_prefix(p))?;
        let Orden::AbrirCarpeta(c) = orden::interpretar(&format!("abri {resto}")) else {
            return None;
        };
        match ultima {
            Orden::Ordenar(_) => Some(Orden::Ordenar(c)),
            Orden::AbrirCarpeta(_) => Some(Orden::AbrirCarpeta(c)),
            Orden::Deshacer(_) => Some(Orden::Deshacer(Some(c))),
            _ => None,
        }
    }

    /// «me llamo ...» y «cómo me llamo».
    fn presentarse(&mut self, texto: &str, normal: &str) -> io::Result<bool> {
        for prefijo in ["yo me llamo ", "me llamo ", "mi nombre es ", "llamame "] {
            if normal.starts_with(prefijo) {
                let pedido: String = texto.trim().chars().skip(prefijo.chars().count()).collect();
                match charla::guardar_nombre(&pedido) {
                    Ok(n) => self.decir(&format!("¡Un gusto, {n}! Me voy a acordar."))?,
                    Err(mensaje) => self.decir(&mensaje)?,
                }
                return Ok(true);
            }
        }
        if matches!(
            normal,
            "como me llamo"
                | "quien soy"
                | "quien soy yo"
                | "sabes mi nombre"
                | "sabes como me llamo"
        ) {
            match charla::nombre() {
                Some(n) => self.decir(&format!("Te llamás {n}."))?,
                None => self.decir("Todavía no sé. Decime «me llamo ...».")?,
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Muestra las aplicaciones que encontró, para saber qué nombre pedir.
    fn listar(&mut self, filtro: &str) -> io::Result<()> {
        let mut nombres: Vec<String> = apps::conocidas()
            .into_iter()
            .map(|a| a.nombre)
            .filter(|n| normalizar(n).contains(filtro) && !apps::es_desinstalador(n))
            .collect();
        nombres.sort_by_key(|n| normalizar(n));
        nombres.dedup();
        for nombre in &nombres {
            self.decir(&format!("  {nombre}"))?;
        }
        self.decir(&format!("{} aplicaciones.", nombres.len()))
    }

    fn ejecutar(&mut self, orden: Orden) -> io::Result<()> {
        self.ultimo_saber = false;
        if matches!(
            orden,
            Orden::Ordenar(_)
                | Orden::AbrirCarpeta(_)
                | Orden::Deshacer(_)
                | Orden::AbrirAplicacion(_)
        ) {
            self.ultima_orden = Some(orden.clone());
        }
        match orden {
            Orden::Ayuda => self.ayuda(),
            Orden::Info => self.info(),
            Orden::Medir => self.medir(),
            Orden::Salir => Ok(()),
            Orden::AbrirCarpeta(c) => {
                let Some(ruta) = plataforma::carpeta(c) else {
                    return self.decir(&format!("No encontré {}.", c.nombre()));
                };
                match plataforma::abrir_ruta(&ruta) {
                    Ok(()) => self.decir(&format!("Abriendo {}.", c.nombre())),
                    Err(e) => self.decir(&format!("No pude abrirla: {e}")),
                }
            }
            Orden::AbrirAplicacion(nombre) => self.abrir(&nombre),
            Orden::AbrirResultado(n) => self.abrir_resultado(n),
            Orden::Buscar { tipo, palabras } => self.buscar(&tipo, &palabras),
            Orden::Ordenar(c) => self.ordenar(c),
            Orden::Deshacer(c) => self.deshacer(c),
            Orden::Rechazada => self.decir("No borro ni formateo nada."),
            Orden::Desconocida => self.decir("No entendí."),
        }
    }

    fn abrir(&mut self, nombre: &str) -> io::Result<()> {
        let apps = apps::conocidas();
        match apps::elegir(&apps, nombre).as_slice() {
            [] if self.conversando => self.buscar_programa(nombre),
            [] => self.decir(&format!(
                "No encontré ninguna aplicación «{nombre}». Con «apps» ves las que conozco."
            )),
            [app] => match plataforma::abrir_aplicacion(app) {
                Ok(()) => self.decir(&format!("Abriendo {}.", app.nombre)),
                Err(e) => self.decir(&format!("No pude abrir {}: {e}", app.nombre)),
            },
            varias => {
                self.decir("Hay varias parecidas. Pedime una por su nombre completo:")?;
                for app in varias.iter().take(10) {
                    self.decir(&format!("  {}", app.nombre))?;
                }
                Ok(())
            }
        }
    }

    /// Abre un archivo o carpeta encontrado por una búsqueda anterior.
    fn abrir_resultado(&mut self, n: usize) -> io::Result<()> {
        let elegido = if n == 0 {
            self.ultimos.last()
        } else {
            self.ultimos.get(n - 1)
        };
        let Some(ruta) = elegido.cloned() else {
            return self.decir("No tengo ese resultado. Primero buscá algo.");
        };
        if es_programa(&ruta) {
            return self.decir(
                "Ese es un programa o un script: no lo ejecuto desde una búsqueda. \
                 Pedime «abrí <nombre>» y lo confirmamos.",
            );
        }
        if self.conversando && !self.si(&format!("¿Abro {}? (s/n) ", ruta.display()))? {
            return self.decir("Listo, no lo abro.");
        }
        match plataforma::abrir_ruta(&ruta) {
            Ok(()) => self.decir("Abierto."),
            Err(e) => self.decir(&format!("No pude abrirlo: {e}")),
        }
    }

    /// No la conoce: ofrece buscar el programa, confirma cada candidato antes
    /// de ejecutarlo y, si era el correcto, lo recuerda.
    fn buscar_programa(&mut self, nombre: &str) -> io::Result<()> {
        let aviso = format!("No conozco «{nombre}». ¿Busco su programa en la PC? (s/n) ");
        if !self.si(&aviso)? {
            return self.decir("Bueno, lo dejo ahí.");
        }
        let Some(raiz) = plataforma::carpeta(Carpeta::Personal) else {
            return self.decir("No encontré tu carpeta personal.");
        };
        let palabras: Vec<String> = normalizar(nombre)
            .split_whitespace()
            .map(String::from)
            .collect();
        let mut primero = plataforma::carpetas_programas();
        primero.extend(
            [Carpeta::Escritorio, Carpeta::Descargas]
                .into_iter()
                .filter_map(plataforma::carpeta),
        );
        self.decir("Buscando programas (hasta 1 minuto)...")?;
        self.salida.flush()?;
        let mut candidatos: Vec<PathBuf> = Vec::new();
        buscar::buscar(
            &primero,
            &raiz,
            &Tipo::Ejecutable,
            &palabras,
            true,
            |ruta| {
                let n = normalizar(&ruta.to_string_lossy());
                // Desinstaladores y similares no se ofrecen.
                let molesto = ["unins", "uninstall", "crashpad", "crashhandler", "setup"];
                if !molesto
                    .iter()
                    .any(|m| n.rsplit(['/', '\\']).next().unwrap_or("").contains(m))
                {
                    candidatos.push(ruta.to_path_buf());
                }
            },
        );
        // Las rutas más cortas suelen ser el programa principal.
        candidatos.sort_by_key(|r| r.components().count());
        if candidatos.is_empty() {
            return self.decir("No encontré ningún programa con ese nombre.");
        }
        for ruta in candidatos.into_iter().take(5) {
            if !self.si(&format!("¿Es este? {} (s/n) ", ruta.display()))? {
                continue;
            }
            let app = apps::App {
                nombre: nombre.to_string(),
                comando: vec![ruta.to_string_lossy().into_owned()],
                ruta: ruta.clone(),
            };
            if let Err(e) = plataforma::abrir_aplicacion(&app) {
                return self.decir(&format!("No pude abrirlo: {e}"));
            }
            return match apps::guardar(nombre, &ruta) {
                Ok(()) => self.decir(&format!(
                    "Listo. La próxima vez «abrí {nombre}» lo abre directo."
                )),
                Err(e) => self.decir(&format!("Lo abrí, pero no pude recordarlo: {e}")),
            };
        }
        self.decir("No hay más candidatos.")
    }

    fn buscar(&mut self, tipo: &Tipo, palabras: &[String]) -> io::Result<()> {
        let Some(raiz) = plataforma::carpeta(Carpeta::Personal) else {
            return self.decir("No encontré tu carpeta personal.");
        };
        let indice = archivo_datos("indice.txt").filter(|r| r.is_file());
        self.decir("Buscando por nombre (hasta 1 minuto; Ctrl+C cierra)...")?;
        self.salida.flush()?;
        let primero: Vec<PathBuf> = [Carpeta::Escritorio, Carpeta::Descargas, Carpeta::Documentos]
            .into_iter()
            .filter_map(plataforma::carpeta)
            .collect();

        let empezo = Instant::now();
        let mut hallados: Vec<PathBuf> = Vec::new();
        let salida = &mut self.salida;
        let mut al_hallar = |ruta: &Path| {
            hallados.push(ruta.to_path_buf());
            // Si falla la escritura, lo informa la línea siguiente.
            let _ = writeln!(salida, "  {}) {}", hallados.len(), ruta.display());
        };
        // Con índice se mira en vivo lo más usado y el resto sale del archivo.
        let mut r = buscar::buscar(
            &primero,
            &raiz,
            tipo,
            palabras,
            indice.is_none(),
            &mut al_hallar,
        );
        let mut edad = None;
        if let Some(indice) = &indice {
            if r.encontrados < buscar::MAXIMO {
                edad = buscar::antiguedad(indice);
                let falta = buscar::MAXIMO - r.encontrados;
                if let Ok(otro) = buscar::buscar_en_indice(
                    indice,
                    &primero,
                    tipo,
                    palabras,
                    falta,
                    &mut al_hallar,
                ) {
                    r.encontrados += otro.encontrados;
                    r.mirados += otro.mirados;
                    r.incompleto |= otro.incompleto;
                }
            }
        }
        let total = hallados.len();
        self.ultimos = hallados;

        if total == 0 {
            self.decir(&format!(
                "No encontré nada ({} nombres mirados).",
                r.mirados
            ))?;
        } else if total == 1 {
            self.decir("Podés decir «abrilo».")?;
        } else {
            self.decir("Podés decir «abrí el primero», «abrí el 2», etc.")?;
        }
        if let Some(edad) = edad {
            self.decir(&format!(
                "(Incluye un índice de hace {}; «indexar» lo actualiza.)",
                hace(edad)
            ))?;
        }
        if r.incompleto {
            self.decir("(Corté antes de terminar: probá con un nombre más preciso.)")?;
        }
        if indice.is_none() && empezo.elapsed().as_secs() >= 5 {
            self.decir("Tip: escribí «indexar» y las próximas búsquedas son mucho más rápidas.")?;
        }
        Ok(())
    }

    fn indexar(&mut self) -> io::Result<()> {
        let (Some(raiz), Some(destino)) = (
            plataforma::carpeta(Carpeta::Personal),
            archivo_datos("indice.txt"),
        ) else {
            return self.decir("No sé dónde guardar el índice.");
        };
        self.decir("Armando el índice de tu carpeta personal (hasta 5 minutos)...")?;
        self.salida.flush()?;
        let empezo = Instant::now();
        let salida = &mut self.salida;
        let resultado = buscar::crear_indice(&raiz, &destino, |n| {
            let _ = writeln!(salida, "  {n} elementos...");
        });
        match resultado {
            Ok(n) => self.decir(&format!(
                "Listo: {n} elementos en {:.0} s. Las búsquedas ya no recorren el disco; \
                 repetí «indexar» de vez en cuando para actualizarlo.",
                empezo.elapsed().as_secs_f64()
            )),
            Err(e) => self.decir(&format!("No pude armar el índice: {e}")),
        }
    }

    fn ordenar(&mut self, c: Carpeta) -> io::Result<()> {
        let (Some(carpeta), Some(historial)) =
            (plataforma::carpeta(c), archivo_datos("historial.txt"))
        else {
            return self.decir(&format!("No encontré {}.", c.nombre()));
        };
        let plan = match ordenar::planificar(&carpeta) {
            Ok(p) => p,
            Err(e) => return self.decir(&format!("No pude revisar {}: {e}", c.nombre())),
        };
        if plan.movimientos.is_empty() {
            self.decir(&format!(
                "No hay archivos sueltos para ordenar en {}.",
                c.nombre()
            ))?;
            if plan.saltados > 0 {
                self.decir(&format!(
                    "({} no se tocan: ya hay otro con ese nombre.)",
                    plan.saltados
                ))?;
            }
            return Ok(());
        }

        // Vista previa, agrupada por categoría (el plan viene ordenado).
        self.decir(&format!(
            "Esto haría en {} (los muevo a la subcarpeta «{}»):",
            c.nombre(),
            ordenar::DESTINO
        ))?;
        let mut grupos: Vec<(&str, Vec<String>)> = Vec::new();
        for m in &plan.movimientos {
            let nombre = m
                .desde
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            match grupos.last_mut() {
                Some((c, v)) if *c == m.categoria => v.push(nombre),
                _ => grupos.push((m.categoria, vec![nombre])),
            }
        }
        for (categoria, nombres) in &grupos {
            let ejemplos = nombres
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let mas = nombres.len().saturating_sub(4);
            let mas = if mas > 0 {
                format!(" y {mas} más")
            } else {
                String::new()
            };
            self.decir(&format!(
                "  {categoria} ({}): {ejemplos}{mas}",
                nombres.len()
            ))?;
        }
        self.decir("No toco accesos directos, programas, carpetas ni archivos ocultos.")?;
        if plan.saltados > 0 {
            self.decir(&format!(
                "({} quedan donde están: ya hay otro con ese nombre.)",
                plan.saltados
            ))?;
        }
        if plan.truncado {
            self.decir("(Son muchos: hago los primeros 1000 y después repetís.)")?;
        }
        if !self.conversando {
            return self
                .decir("Eso fue solo la vista previa. Para mover, usá el modo interactivo.");
        }
        if !self.si(&format!(
            "¿Muevo {} archivos? (s/n) ",
            plan.movimientos.len()
        ))? {
            return self.decir("No toco nada.");
        }

        let ahora = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let id = ordenar::siguiente_id(&historial, ahora);
        match ordenar::ejecutar(&historial, &carpeta, &plan, id) {
            Ok(informe) => {
                self.decir(&format!(
                    "Listo: moví {} de {} archivos. Si no te gusta, escribí «deshacer».",
                    informe.hechos,
                    plan.movimientos.len()
                ))?;
                self.problemas(&informe.problemas)
            }
            Err(e) => self.decir(&format!("Me frené: {e}")),
        }
    }

    fn deshacer(&mut self, c: Option<Carpeta>) -> io::Result<()> {
        let Some(historial) = archivo_datos("historial.txt") else {
            return self.decir("No sé dónde está mi historial.");
        };
        let filtro = match c {
            Some(c) => match plataforma::carpeta(c) {
                Some(ruta) => Some(ruta),
                None => return self.decir(&format!("No encontré {}.", c.nombre())),
            },
            None => None,
        };
        let Some(lote) = ordenar::ultimo_lote(&historial, filtro.as_deref()) else {
            return self.decir("No tengo ningún ordenamiento para deshacer.");
        };
        let n = ordenar::pendientes(&lote);
        if n == 0 {
            let _ = ordenar::cerrar(&historial, &lote);
            return self.decir("Los archivos de ese ordenamiento ya no están donde los dejé.");
        }
        self.decir(&format!(
            "Voy a devolver {n} archivos a su lugar en {} (solo los que sigan donde los dejé).",
            lote.carpeta.display()
        ))?;
        if !self.conversando {
            return self.decir("Eso fue solo el aviso. Para deshacer, usá el modo interactivo.");
        }
        if !self.si("¿Los devuelvo? (s/n) ")? {
            return self.decir("No toco nada.");
        }
        let informe = ordenar::deshacer(&historial, &lote);
        self.decir(
            &format!("Listo: devolví {n} archivos.")
                .replace(&n.to_string(), &informe.hechos.to_string()),
        )?;
        self.problemas(&informe.problemas)
    }

    fn problemas(&mut self, problemas: &[String]) -> io::Result<()> {
        if problemas.is_empty() {
            return Ok(());
        }
        self.decir(&format!(
            "{} no se pudieron mover (no pisé nada):",
            problemas.len()
        ))?;
        for p in problemas.iter().take(8) {
            self.decir(&format!("  {p}"))?;
        }
        Ok(())
    }

    /// Las reglas no alcanzaron: opina la red neuronal.
    fn adivinar(&mut self, texto: &str) -> io::Result<()> {
        // Si quien habla afirma algo con fechas o cifras sobre el tema de recién, se
        // contrasta con el artículo en vez de dar la razón.
        if self.ultimo_saber {
            if let Some((titulo, intro)) = &self.ultimo_articulo {
                match verdad::contrasta(texto, intro) {
                    Some(verdad::Veredicto::Coincide) => {
                        let m =
                            format!("Sí, eso coincide con lo que dice Wikipedia sobre «{titulo}».");
                        return self.decir(&m);
                    }
                    Some(verdad::Veredicto::NoCoincide) => {
                        let m = format!(
                            "No, eso no coincide con Wikipedia. Sobre «{titulo}» dice: {}",
                            resumen_corto(intro, 260)
                        );
                        return self.decir(&m);
                    }
                    Some(verdad::Veredicto::NoSe(c)) => {
                        let m = format!(
                            "Eso no lo puedo confirmar: el texto de Wikipedia que tengo sobre «{titulo}» no trae {c}. No lo doy por cierto."
                        );
                        return self.decir(&m);
                    }
                    None => {}
                }
            }
        }
        let opciones = self.cerebro.pensar(texto);
        let (intencion, seguridad) = opciones[0];
        // Con modelo de lenguaje, todo lo que es charla lo contesta él.
        let es_charla = matches!(
            intencion,
            Intencion::Saludo
                | Intencion::Estado
                | Intencion::Gracias
                | Intencion::Despedida
                | Intencion::Identidad
                | Intencion::Queja
                | Intencion::Internet
                | Intencion::Animo
                | Intencion::Nada
        );
        let hay_lenguaje = self.charla_ia && ruta_lenguaje().is_some();
        let corta = texto.split_whitespace().count() <= 5;
        // Una pregunta de las de «qué/por qué/cómo…» se prueba primero con Wikipedia;
        // si no hay un artículo que calce bien, la contesta la charla.
        let no_factual = matches!(
            intencion,
            Intencion::Estado
                | Intencion::Saludo
                | Intencion::Identidad
                | Intencion::Gracias
                | Intencion::Despedida
                | Intencion::Queja
                | Intencion::Animo
                | Intencion::Hora
                | Intencion::Fecha
                | Intencion::Calculo
                | Intencion::Capacidades
                | Intencion::Chiste
                | Intencion::Abrir
                | Intencion::Buscar
                | Intencion::Ordenar
                | Intencion::Deshacer
        );
        if hay_lenguaje
            && !no_factual
            && es_pregunta_factual(texto)
            && !(self.ultimo_saber
                && corta
                && !normalizar(texto).starts_with("que es ")
                && !normalizar(texto).starts_with("quien es "))
            && self.saber(texto, true, UMBRAL_WIKIPEDIA)?
        {
            return Ok(());
        }
        if es_charla && hay_lenguaje {
            self.ultimo_saber = false;
            return self.charlar(texto);
        }
        // «¿y cuándo nació?» después de una respuesta de Wikipedia: sigue el tema.
        if hay_lenguaje && self.ultimo_saber && corta && intencion == Intencion::Saber {
            return self.seguir_tema(texto);
        }
        // La red no entiende negaciones: ante un «no ...» no propone acciones.
        let es_accion = matches!(
            intencion,
            Intencion::Abrir | Intencion::Buscar | Intencion::Ordenar | Intencion::Deshacer
        );
        if es_accion && normalizar(texto).split_whitespace().next() == Some("no") {
            return self.decir("Perfecto, no hago nada.");
        }

        // Si no se entiende y hay con quién hablar, se habla en vez de preguntar.
        let dudosa = seguridad < SEGURIDAD_MINIMA
            || seguridad - opciones.get(1).map_or(0.0, |o| o.1) < VENTAJA_MINIMA;
        if hay_lenguaje && dudosa {
            return self.charlar(texto);
        }
        let ventaja = seguridad - opciones.get(1).map_or(0.0, |o| o.1);
        if seguridad < SEGURIDAD_MINIMA || ventaja < VENTAJA_MINIMA {
            // Último recurso antes de pedir que me enseñen: el modelo elige qué
            // querías hacer, y el código arma y valida la orden.
            if self.interpretar_con_modelo(texto)? {
                return Ok(());
            }
            return self.ensenar(texto);
        }

        // Si la red dice «abrir/buscar/ordenar» pero las reglas no entendieron el pedido,
        // el modelo elige entre las acciones de la lista (y se confirma).
        if es_accion && self.interpretar_con_modelo(texto)? {
            return Ok(());
        }

        match intencion {
            Intencion::Capacidades => self.ayuda(),
            Intencion::Saber => {
                let con = self.charla_ia;
                self.saber(texto, con, 0.0).map(|_| ())
            }
            Intencion::Calculo => self.decir(
                "Esa cuenta no la pude resolver. Probá así: «cuánto es 12 por 7», \
                 «raíz cuadrada de 144», «el 20 % de 300», «2 elevado a 10».",
            ),
            Intencion::Hora => match plataforma::ahora() {
                Some(f) => self.decir(&charla::hora(&f)),
                None => self.decir("No pude leer el reloj."),
            },
            Intencion::Fecha => match plataforma::ahora() {
                Some(f) => self.decir(&charla::fecha(&f)),
                None => self.decir("No pude leer el reloj."),
            },
            // Sin pedido reconocible: si hay modelo de lenguaje, se charla.
            Intencion::Nada if ruta_lenguaje().is_some() && seguridad >= 0.5 => self.charlar(texto),
            // Si está muy segura de que no es un pedido, no insiste.
            Intencion::Nada if seguridad >= 0.8 => self.decir("Eso no lo sé hacer."),
            Intencion::Nada => {
                self.decir("Eso me parece que no lo sé hacer.")?;
                self.ensenar(texto)
            }
            accion if es_accion => {
                let verbo = match accion {
                    Intencion::Abrir => "abrir algo",
                    Intencion::Buscar => "buscar algo",
                    Intencion::Ordenar => "ordenar una carpeta",
                    _ => "deshacer",
                };
                if !self.conversando {
                    return self.decir(&format!("Creo que querés {verbo}."));
                }
                // Si se puede, pregunta por algo concreto.
                let propuesta = match completar(texto, accion) {
                    Some(Orden::AbrirAplicacion(nombre)) => format!("abrir {nombre}"),
                    Some(Orden::AbrirCarpeta(c)) => format!("abrir {}", c.nombre()),
                    Some(Orden::Ordenar(c)) => format!("ordenar {}", c.nombre()),
                    _ => verbo.to_string(),
                };
                match self
                    .preguntar(&format!("¿Querés {propuesta}? (s/n) "))?
                    .map(|r| normalizar(&r))
                    .as_deref()
                {
                    Some("s" | "si") => self.confirmada(texto, accion),
                    Some("n" | "no") => self.ensenar(texto),
                    _ => self.decir("Lo dejo ahí."),
                }
            }
            charla => match charla::respuesta(charla) {
                Some(r) => self.decir(&r),
                None => Ok(()),
            },
        }
    }

    /// Abre el modelo de lenguaje si todavía no se abrió. `false` si no se puede.
    fn cargar_lenguaje(&mut self) -> io::Result<bool> {
        if self.lenguaje.is_none() {
            let Some(ruta) = ruta_lenguaje() else {
                return Ok(false);
            };
            self.decir("(Cargando el modelo de lenguaje; la primera vez tarda un poco...)")?;
            self.salida.flush()?;
            match Lenguaje::abrir(&ruta) {
                Ok(mut l) => {
                    if let Some(dir) = plataforma::carpeta_datos() {
                        l.con_cache(dir.join("cache"));
                    }
                    self.lenguaje = Some(l);
                }
                Err(e) => {
                    self.decir(&format!("No pude abrir el modelo de lenguaje: {e}"))?;
                    return Ok(false);
                }
            }
        }
        Ok(self.lenguaje.is_some())
    }

    /// Pide una respuesta al modelo de lenguaje y la muestra a medida que sale.
    /// `None` si no está el modelo o falló (ya se avisó).
    fn generar(&mut self, sistema: &str, pregunta: &str, max: usize) -> io::Result<Option<String>> {
        if !self.cargar_lenguaje()? {
            return Ok(None);
        }
        let Some(modelo) = self.lenguaje.as_ref() else {
            return Ok(None);
        };
        // Si la charla ya es muy larga, se empieza de nuevo.
        if self.sesion.as_ref().is_none_or(|s| s.pos > 1400) {
            self.sesion = Some(modelo.nueva_sesion());
        }
        let Some(sesion) = self.sesion.as_mut() else {
            return Ok(None);
        };
        let salida = &mut self.salida;
        let inicio = Instant::now();
        let resultado = modelo.turno(sesion, sistema, pregunta, max, 1.1, &mut |t| {
            let _ = write!(salida, "{t}");
            let _ = salida.flush();
        });
        writeln!(self.salida)?;
        if let Ok(t) = &resultado {
            self.decir(&format!(
                "({} caracteres en {:.1} s)",
                t.chars().count(),
                inicio.elapsed().as_secs_f64()
            ))?;
        }
        match resultado {
            Ok(t) if !t.trim().is_empty() => Ok(Some(t)),
            Ok(_) => Ok(None),
            Err(e) => {
                self.decir(&format!("No pude generar la respuesta: {e}"))?;
                Ok(None)
            }
        }
    }

    /// Cómo se presenta y se comporta el modelo en toda la charla.
    fn sistema(&self) -> String {
        let con = charla::nombre().map_or(String::new(), |n| {
            format!(" Con quien hablás se llama {n}.")
        });
        format!(
            "Sos Velin Pal, un asistente de escritorio que corre sin internet en la computadora \
             de quien te habla.{con} Respondé siempre en español rioplatense, aunque te escriban en otro idioma, de forma amable y breve \
             (máximo tres oraciones). No inventes datos: si no sabés algo, decilo. Si quien te habla \
             afirma algo que no sabés si es cierto, no lo des por cierto. Cuando te pasen \
             un texto de Wikipedia, respondé usando solo ese texto. En este modo no podés abrir \
             ni modificar nada."
        )
    }

    /// El modelo de lenguaje elige una de las acciones de una lista (una letra);
    /// la frase la arma el código y la ejecuta solo si el usuario confirma.
    /// `true` si se encargó del pedido.
    fn interpretar_con_modelo(&mut self, texto: &str) -> io::Result<bool> {
        if !self.conversando || ruta_lenguaje().is_none() || !self.cargar_lenguaje()? {
            return Ok(false);
        }
        let Some(modelo) = self.lenguaje.as_ref() else {
            return Ok(false);
        };
        // Sesión aparte: esto no entra en la charla.
        let mut sesion = modelo.nueva_sesion();
        let Ok(probas) = modelo.elegir(
            &mut sesion,
            acciones::SISTEMA_ELEGIR,
            &acciones::pregunta_de_opciones(texto),
            acciones::LETRAS,
        ) else {
            return Ok(false);
        };
        let (mejor, p) = probas
            .iter()
            .copied()
            .enumerate()
            .fold((0, 0.0f32), |a, (i, x)| if x > a.1 { (i, x) } else { a });
        if std::env::var_os("VELIN_DEBUG").is_some() {
            eprintln!("[modelo] {probas:.2?}");
        }
        if p < 0.5 {
            return Ok(false);
        }
        let Some(frase) = acciones::frase_para(mejor, texto) else {
            return Ok(false);
        };
        let normal = normalizar(&frase);
        let entendible = acciones::interpretar(&frase, &normal).is_some()
            || orden::interpretar(&frase) != Orden::Desconocida;
        if !entendible {
            return Ok(false);
        }
        if !self.si(&format!("¿Quisiste decir «{frase}»? (s/n) "))? {
            return Ok(false);
        }
        self.atender(&frase)?;
        Ok(true)
    }

    /// Una pregunta corta sobre el tema de recién: el modelo responde viendo el
    /// texto de Wikipedia, para no inventar.
    fn seguir_tema(&mut self, texto: &str) -> io::Result<()> {
        let Some((titulo, intro)) = self.ultimo_articulo.clone() else {
            return self.charlar(texto);
        };
        let consulta = format!(
            "Texto de Wikipedia sobre «{titulo}»: {}\nPregunta: {}\nRespondé solo con lo que dice \
             ese texto; si no lo dice, contestá que ahí no figura.",
            resumen_corto(&intro, 320),
            texto.trim()
        );
        let sistema = self.sistema();
        self.generar(&sistema, &consulta, 120)?;
        Ok(())
    }

    /// Conversación libre con el modelo de lenguaje.
    fn charlar(&mut self, texto: &str) -> io::Result<()> {
        if ruta_lenguaje().is_none() {
            return self.decir(
                "Para charlar de cualquier cosa necesito el archivo lenguaje.bin \
                 (se baja una sola vez de https://github.com/Brhenja/Velin-Pal/releases).",
            );
        }
        // Texto sin sentido (teclazos): el modelo se pone a inventar, mejor decirlo.
        if self.cargar_lenguaje()?
            && self
                .lenguaje
                .as_ref()
                .is_some_and(|m| m.parece_ruido(texto))
        {
            self.ultimo_saber = false;
            return self.decir("No te entendí. ¿Me lo decís de otra forma?");
        }
        let sistema = self.sistema();
        self.generar(&sistema, texto, 120)?;
        Ok(())
    }

    /// Responde con la introducción del artículo de Wikipedia que mejor calza.
    /// Con `umbral` > 0 solo responde si el artículo calza bien; si no, devuelve
    /// `false` sin decir nada (para probar con preguntas que quizá no son de Wikipedia).
    fn saber(&mut self, pregunta: &str, con_lenguaje: bool, umbral: f32) -> io::Result<bool> {
        let callado = umbral > 0.0;
        if self.wiki.is_none() {
            let Some(ruta) = ruta_wikipedia() else {
                if callado {
                    return Ok(false);
                }
                if con_lenguaje && ruta_lenguaje().is_some() {
                    self.charlar(pregunta)?;
                    return Ok(true);
                }
                self.decir(&format!(
                    "Para responder eso necesito el archivo wikipedia.bin (se baja una sola vez de \
                     https://github.com/Brhenja/Velin-Pal/releases). Ponelo en: {}",
                    plataforma::carpeta_datos().map_or("(carpeta de datos)".into(), |c| c.display().to_string())
                ))?;
                return Ok(true);
            };
            match Wikipedia::abrir(&ruta) {
                Ok(w) => self.wiki = Some(w),
                Err(e) => {
                    if !callado {
                        self.decir(&format!("No pude abrir {}: {e}", ruta.display()))?;
                    }
                    return Ok(!callado);
                }
            }
        }
        let tema = wikipedia::tema(pregunta);
        let Some(wiki) = self.wiki.as_mut() else {
            return Ok(false);
        };
        let inicio = Instant::now();
        let resultados = match wiki.buscar(&tema, 3, normalizar(pregunta).starts_with("quien")) {
            Ok(r) => r,
            Err(e) => {
                if !callado {
                    self.decir(&format!("Se rompió la lectura de Wikipedia: {e}"))?;
                }
                return Ok(!callado);
            }
        };
        let ms = inicio.elapsed().as_secs_f64() * 1000.0;
        if std::env::var_os("VELIN_DEBUG").is_some() {
            for a in &resultados {
                eprintln!("[wiki] {:.1} {}", a.puntaje, a.titulo);
            }
        }
        let Some(primero) = resultados.first().filter(|a| a.puntaje >= umbral) else {
            if !callado {
                self.decir(&format!("No encontré nada sobre «{tema}» en Wikipedia."))?;
            }
            return Ok(!callado);
        };
        self.ultimo_saber = true;
        let (titulo, intro) = (primero.titulo.clone(), primero.intro.clone());
        self.ultimo_articulo = Some((titulo.clone(), intro.clone()));
        // Una definición de un artículo que se llama justo así se responde con su
        // texto: es instantáneo y no puede inventar nada.
        let n = normalizar(pregunta);
        let es_definicion = [
            "que es ",
            "que son ",
            "quien es ",
            "quien fue ",
            "quienes fueron ",
            "quienes son ",
            "que fue ",
        ]
        .iter()
        .any(|p| n.starts_with(p));
        if es_definicion && primero.puntaje >= 100.0 {
            self.decir(&format!("{titulo}: {}", resumen_corto(&intro, 420)))?;
            self.decir("(Texto de Wikipedia, CC BY-SA.)")?;
            return Ok(true);
        }
        let otros: Vec<String> = resultados[1..].iter().map(|a| a.titulo.clone()).collect();
        if con_lenguaje && ruta_lenguaje().is_some() {
            let breve = resumen_corto(&intro, 320);
            let consulta = format!(
                "Respondé usando solo este texto de Wikipedia («{titulo}»), en dos oraciones; \
                 si no alcanza, decilo.\nTexto: {breve}\nPregunta: {}",
                pregunta.trim()
            );
            let sistema = self.sistema();
            if self.generar(&sistema, &consulta, 160)?.is_some() {
                self.decir(&format!("(Fuente: Wikipedia, «{titulo}». Respuesta armada por el modelo: puede fallar.)"))?;
                return Ok(true);
            }
        }
        self.decir(&format!("Wikipedia · {titulo}"))?;
        self.decir(&intro)?;
        if !otros.is_empty() {
            self.decir(&format!("(También podría ser: {}.)", otros.join(", ")))?;
        }
        self.decir(&format!(
            "(Buscado en {ms:.0} ms. Texto de Wikipedia, licencia CC BY-SA.)"
        ))?;
        Ok(true)
    }

    fn ensenar(&mut self, texto: &str) -> io::Result<()> {
        if !self.conversando {
            return self.decir("No entendí.");
        }
        self.decir(
            "Enseñame: ¿qué querías? 1) abrir  2) buscar  3) ordenar  4) deshacer  5) nada",
        )?;
        let respuesta = self
            .preguntar("O escribí: calculo, hora, fecha, chiste, saludo, animo, internet... (Enter = saltear) ")?
            .map(|r| normalizar(&r))
            .unwrap_or_default();
        // «1 paint»: la intención y, de paso, qué abrir.
        let (clave, objetivo) = respuesta
            .split_once(' ')
            .unwrap_or((respuesta.as_str(), ""));
        if clave == "1" && !objetivo.is_empty() {
            if let Err(e) = self.cerebro.aprender(texto, Intencion::Abrir) {
                self.decir(&format!("No pude guardarlo: {e}"))?;
            } else {
                self.decir("Anotado, lo aprendo.")?;
            }
            return self.abrir(objetivo);
        }
        let intencion = match respuesta.as_str() {
            "" => return self.decir("Lo dejo ahí."),
            "1" => Intencion::Abrir,
            "2" => Intencion::Buscar,
            "3" => Intencion::Ordenar,
            "4" => Intencion::Deshacer,
            "5" => Intencion::Nada,
            nombre => match cerebro::TODAS.iter().find(|t| t.1 == nombre) {
                Some(t) => t.0,
                None => return self.decir("Esa no la conozco, lo dejo ahí."),
            },
        };
        self.confirmada(texto, intencion)
    }

    /// Guarda el ejemplo y, si puede completar los datos, actúa.
    fn confirmada(&mut self, texto: &str, intencion: Intencion) -> io::Result<()> {
        match self.cerebro.aprender(texto, intencion) {
            Ok(()) => self.decir("Anotado, lo aprendo.")?,
            Err(e) => self.decir(&format!("No pude guardarlo: {e}"))?,
        }
        match completar(texto, intencion) {
            Some(orden) => self.ejecutar(orden),
            None if intencion == Intencion::Nada => Ok(()),
            None => self.decir("Me falta saber sobre qué. Decímelo así: «abrí ...» o «buscá ...»."),
        }
    }

    fn aprendido(&mut self) -> io::Result<()> {
        let lista = self.cerebro.aprendidas();
        if lista.is_empty() {
            return self.decir("Todavía no me enseñaste nada.");
        }
        let desde = lista.len().saturating_sub(15);
        for (i, (frase, intencion)) in lista.iter().enumerate().skip(desde) {
            self.decir(&format!("  {:>3}  {intencion:10} {frase}", i + 1))?;
        }
        self.decir(&format!(
            "{} cosas aprendidas. «olvidar» quita la última; «olvidar 7» quita la número 7.",
            lista.len()
        ))
    }

    fn olvidar(&mut self, numero: Option<usize>) -> io::Result<()> {
        let r = match numero {
            Some(n) => self.cerebro.olvidar_numero(n),
            None => self.cerebro.olvidar_ultima(),
        };
        match r {
            Ok(Some(frase)) => self.decir(&format!("Listo, me olvido de «{frase}».")),
            Ok(None) => self.decir("No hay nada que olvidar con ese número."),
            Err(e) => self.decir(&format!("No pude: {e}")),
        }
    }

    fn mostrar_pensamiento(&mut self, frase: &str) -> io::Result<()> {
        let antes = Instant::now();
        let opciones = self.cerebro.pensar(frase);
        let ms = antes.elapsed().as_secs_f64() * 1000.0;
        for (intencion, p) in opciones.iter().take(3) {
            let barra = "#".repeat((p * 30.0).round() as usize);
            let nombre = format!("{intencion:?}").to_lowercase();
            self.decir(&format!("{nombre:11} {:3.0} % {barra}", p * 100.0))?;
        }
        self.decir(&format!("({ms:.0} ms)"))
    }

    fn ayuda(&mut self) -> io::Result<()> {
        self.decir("Manejo tu compu: abro programas, carpetas y archivos; busco; ordeno; creo carpetas y archivos nuevos;")?;
        self.decir("voy a carpetas, listo, y te digo cuánto pesa algo. Nunca borro ni piso nada.")?;
        self.decir("Probá: «andá a descargas», «qué hay acá», «cuánto pesa esta carpeta», «subí un nivel»,")?;
        self.decir("«dónde estoy», «creá una carpeta Fotos», «creá un archivo notas.txt con el texto hola»,")?;
        self.decir("«abrí notas.txt», «mi ip», «espacio libre», «procesos», «ping a google.com».")?;
        self.decir("Probá: «abrí paint», «buscá el zip de mods», «ordená el escritorio»,")?;
        self.decir("«deshacé», «y descargas?», «de nuevo», «cuánto es 12 por 7»,")?;
        self.decir("«raíz cuadrada de 144», «contame un chiste», «me llamo ...»,")?;
        self.decir("«qué es una red neuronal», «quién fue San Martín» (con wikipedia.bin).")?;
        self.decir("Si hablás de otra forma, intento adivinar y aprendo de tu respuesta.")?;
        self.decir("modo charla|acciones  activa o apaga la charla con el modelo de lenguaje")?;
        self.decir("pensa <frase>  muestra qué opina la red neuronal")?;
        self.decir("corregir       enseñarle de nuevo la última frase dudosa")?;
        self.decir("aprendido      lo que me enseñaste;  olvidar  quita lo último")?;
        self.decir("apps [texto]   aplicaciones que conozco")?;
        self.decir("indexar        acelera las búsquedas")?;
        self.decir("info           datos del sistema y dónde guardo todo")?;
        self.decir("medir          RAM, CPU y tiempo de este proceso")?;
        self.decir("salir          termina")
    }

    fn info(&mut self) -> io::Result<()> {
        self.decir(&format!("Versión: {}", env!("CARGO_PKG_VERSION")))?;
        self.decir(&format!("Sistema: {}", std::env::consts::OS))?;
        self.decir(&format!("Arquitectura: {}", std::env::consts::ARCH))?;
        #[cfg(target_arch = "x86_64")]
        {
            let si_no = |hay: bool| if hay { "sí" } else { "no" };
            let avx = std::arch::is_x86_feature_detected!("avx");
            let avx2 = std::arch::is_x86_feature_detected!("avx2");
            self.decir(&format!("AVX: {}", si_no(avx)))?;
            self.decir(&format!("AVX2: {}", si_no(avx2)))?;
        }
        if let Some(carpeta) = plataforma::carpeta_datos() {
            self.decir(&format!("Guardo todo en: {}", carpeta.display()))?;
        }
        match ruta_lenguaje() {
            Some(r) => self.decir(&format!("Modelo de lenguaje: {}", r.display()))?,
            None => self.decir("Modelo de lenguaje: no está (lenguaje.bin)")?,
        }
        match ruta_wikipedia() {
            Some(r) => match Wikipedia::abrir(&r) {
                Ok(w) => self.decir(&format!(
                    "Wikipedia: {} artículos ({})",
                    w.cantidad(),
                    r.display()
                ))?,
                Err(e) => self.decir(&format!(
                    "Wikipedia: {} no se puede abrir: {e}",
                    r.display()
                ))?,
            },
            None => self.decir("Wikipedia: no está (wikipedia.bin)")?,
        }
        Ok(())
    }

    fn medir(&mut self) -> io::Result<()> {
        match plataforma::ram_pico_kib() {
            Some(kib) => self.decir(&format!("RAM pico: {:.1} MiB", kib as f64 / 1024.0))?,
            None => self.decir("RAM pico: no disponible")?,
        }
        match plataforma::tiempo_cpu() {
            Some(t) => self.decir(&format!("CPU usada: {:.1} ms", t.as_secs_f64() * 1000.0))?,
            None => self.decir("CPU usada: no disponible")?,
        }
        let abierto = self.inicio.elapsed().as_secs_f64();
        self.decir(&format!("Tiempo abierto: {abierto:.1} s"))
    }
}

fn hace(edad: std::time::Duration) -> String {
    match edad.as_secs() {
        s if s < 90 => "un momento".to_string(),
        s if s < 5400 => format!("{} min", s / 60),
        s if s < 172_800 => format!("{} h", s / 3600),
        s => format!("{} días", s / 86_400),
    }
}

/// Programas y scripts: no se ejecutan desde un resultado de búsqueda.
fn es_programa(ruta: &Path) -> bool {
    if ruta.is_dir() {
        return false;
    }
    let extension = ruta
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    #[cfg(unix)]
    let con_permiso = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(ruta).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    };
    #[cfg(not(unix))]
    let con_permiso = false;
    con_permiso || EJECUTABLES.contains(&extension.as_str())
}

/// La red dice *qué* hacer; acá se saca *sobre qué*.
fn completar(texto: &str, intencion: Intencion) -> Option<Orden> {
    let normal = normalizar(texto);
    let normal = corrector::corregir(&normal).unwrap_or(normal);
    let palabras: Vec<&str> = normal
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .filter(|p| !p.is_empty())
        .collect();
    let carpeta = palabras
        .iter()
        .find_map(|p| match orden::interpretar(&format!("abri {p}")) {
            Orden::AbrirCarpeta(c) => Some(c),
            _ => None,
        });
    match intencion {
        Intencion::Abrir => carpeta
            .map(Orden::AbrirCarpeta)
            .or_else(|| apps::mencionada(&apps::conocidas(), texto).map(Orden::AbrirAplicacion)),
        Intencion::Buscar => {
            // Desde el primer tipo o artículo: «no encuentro [el zip de mods]».
            let desde = palabras.iter().position(|p| {
                matches!(
                    *p,
                    "el" | "la" | "los" | "las" | "un" | "una" | "mi" | "mis"
                )
            })?;
            match orden::interpretar(&format!("busca {}", palabras[desde..].join(" "))) {
                o @ Orden::Buscar { .. } => Some(o),
                _ => None,
            }
        }
        Intencion::Ordenar => carpeta.map(Orden::Ordenar),
        Intencion::Deshacer => Some(Orden::Deshacer(carpeta)),
        _ => None,
    }
}
