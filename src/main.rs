//! Velin Pal: entiende pedidos con reglas y, cuando no alcanzan, con una red
//! neuronal propia que aprende de las correcciones.

mod acciones;
mod api;
mod apps;
mod archivos;
mod buscar;
mod calculo;
mod cerebro;
mod charla;
mod corrector;
mod diario;
mod extras;
mod hacer;
mod hechos;
mod json;
mod modelo;
mod orden;
mod ordenar;
mod plan;
mod plataforma;
mod recordatorios;
mod utiles;
mod verdad;
mod voz;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use cerebro::{Cerebro, Intencion};
use diario::Diario;
use orden::{normalizar, Carpeta, Orden, Tipo};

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
    let mut argumentos: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    // `--fondo`: lo usa el arranque con Windows. Abre en modo conversación y se oculta enseguida.
    let en_fondo = argumentos.len() == 1 && argumentos[0] == "--fondo";
    if en_fondo {
        argumentos.clear();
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
        ultima_identidad: None,
        cwd: Pal::<io::StdinLock<'static>, io::Stdout>::carpeta_inicial(),
        ultimo_objeto: None,
        chat: None,
        modo_charla: false,
        historial: Vec::new(),
    };
    if pal.conversando {
        pal.chat = abrir_chat();
        for r in recordatorios::vencidos() {
            let _ = pal.decir(&format!(
                "Recordatorio que venció mientras no estaba: {}",
                r.texto
            ));
        }
        extras::vigilar_recordatorios();
        voz::encender_si_corresponde();
    }

    if en_fondo {
        let _ = pal.segundo_plano();
    }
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
    /// Lo último que dije sobre qué soy (para «¿seguro?»).
    ultima_identidad: Option<&'static str>,
    /// La carpeta en la que está la sesión («andá a descargas»).
    cwd: PathBuf,
    /// La última carpeta o archivo del que se habló («abrila», «cuánto pesa eso»).
    ultimo_objeto: Option<PathBuf>,
    /// Registro de esta conversación: `chat/chatN.log` en la carpeta de datos.
    chat: Option<std::fs::File>,
    /// Con la API conectada, todo lo que no sea un pedido de la compu se charla.
    modo_charla: bool,
    /// Últimos mensajes de la charla: `("user" | "assistant", texto)`.
    historial: Vec<(&'static str, String)>,
}

impl<E: BufRead, S: Write> Pal<E, S> {
    fn decir(&mut self, texto: &str) -> io::Result<()> {
        self.al_chat(texto);
        voz::decir(texto);
        writeln!(self.salida, "{texto}")
    }

    /// Para lo que no debe quedar en el registro del chat (contraseñas, claves).
    fn decir_privado(&mut self, texto: &str) -> io::Result<()> {
        writeln!(self.salida, "{texto}")
    }

    /// Agrega una línea al registro del chat (tope de 5 MB por conversación).
    fn al_chat(&mut self, texto: &str) {
        if let Some(f) = &mut self.chat {
            if f.metadata().map_or(true, |m| m.len() > 5_000_000) {
                self.chat = None;
                return;
            }
            let _ = writeln!(f, "{texto}");
        }
    }

    /// `None` si se cerró la entrada.
    fn preguntar(&mut self, aviso: &str) -> io::Result<Option<String>> {
        let r = self.preguntar_privado(aviso)?;
        if let Some(t) = &r {
            self.al_chat(&format!("{aviso}{t}"));
        }
        Ok(r)
    }

    /// Como `preguntar`, pero lo que se escribe no queda en el registro (claves).
    fn preguntar_privado(&mut self, aviso: &str) -> io::Result<Option<String>> {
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
                let n = extras::avisos_activos();
                if n > 0
                    && !self.si(&format!(
                        "Hay {n} aviso(s) pendiente(s) y no sonarían si salís. \
                         (Decí «segundo plano» para que sigan.) ¿Salir igual? (s/n) "
                    ))?
                {
                    continue;
                }
                self.decir("Chau.")?;
                voz::esperar_fin(std::time::Duration::from_secs(10));
                break;
            }
            self.atender(&texto)?;
        }
        Ok(())
    }

    fn atender(&mut self, texto: &str) -> io::Result<()> {
        let texto = &expandir(texto);
        let normal = normalizar(texto.trim());
        let (primera, resto) = normal.split_once(' ').unwrap_or((&normal, ""));
        if matches!(
            normal.as_str(),
            "segundo plano"
                | "fondo"
                | "ocultate"
                | "escondete"
                | "minimizate"
                | "quedate de fondo"
                | "pasa a segundo plano"
                | "en segundo plano"
                | "pasate a segundo plano"
        ) {
            return self.segundo_plano();
        }
        if !matches!(
            primera,
            "corregir" | "olvidar" | "aprendido" | "reporte" | "pensa"
        ) {
            self.ultima = Some(texto.to_string());
        }
        if matches!(
            normal.as_str(),
            "charla"
                | "modo charla"
                | "hablemos"
                | "charlemos"
                | "quiero charlar"
                | "quiero hablar"
                | "hablar"
                | "charlar"
                | "hablame"
                | "charlame"
                | "activa la charla"
                | "activar charla"
        ) {
            return self.activar_charla(true);
        }
        if matches!(
            normal.as_str(),
            "charla off"
                | "basta de charla"
                | "modo comandos"
                | "dejemos de hablar"
                | "no quiero hablar"
                | "no hablemos mas"
                | "chau charla"
                | "fin de la charla"
                | "sin charla"
                | "desactiva la charla"
        ) {
            return self.activar_charla(false);
        }
        match normal.as_str() {
            "activa la voz"
            | "activar voz"
            | "ponete la voz"
            | "habla en voz alta"
            | "hablame en voz alta" => return self.voz_comando("activar", texto),
            "apaga la voz" | "callate" | "silencio" | "sin voz" | "desactiva la voz"
            | "apagar voz" => return self.voz_comando("apagar", texto),
            _ => {}
        }
        match primera {
            "pensa" if resto.is_empty() => {
                return self.decir("Poné una frase después: «pensa quiero dibujar».")
            }
            "pensa" => return self.mostrar_pensamiento(resto),
            "apps" => return self.listar(resto),
            "api" => return self.api_comando(resto),
            "voz" => return self.voz_comando(resto, texto),
            "reporte" if resto.is_empty() => return self.reporte(),
            _ if normal.contains("linker") || normal.contains("link.exe") => {
                return self.ayuda_linker();
            }
            "ia" | "preguntar" | "pregunta" | "preguntale" if !resto.is_empty() => {
                let pregunta = texto.trim().split_once(' ').map_or("", |p| p.1);
                return self.saber_api(pregunta, true);
            }
            "ia" | "preguntar" | "pregunta" | "preguntale" => {
                return self
                    .decir("Escribí la pregunta después: «ia cómo se dice hola en japonés».")
            }
            "indexar" if resto.is_empty() => return self.indexar(),
            "aprendido" if resto.is_empty() => return self.aprendido(),
            "olvidar" if resto.is_empty() => return self.olvidar(None),
            "olvidar" if resto.parse::<usize>().is_ok() => {
                return self.olvidar(resto.parse().ok());
            }
            "corregir" if resto.is_empty() => {
                return match self.ultima.clone() {
                    Some(frase) => self.ensenar(&frase),
                    None => self.decir("Todavía no hay nada que corregir."),
                }
            }
            _ => {}
        }
        if self.sobre_objeto(&normal)? {
            return Ok(());
        }
        if let Some(u) = utiles::interpretar(texto.trim(), &normal) {
            return self.util(u);
        }
        if let Some(a) = archivos::interpretar(texto.trim(), &normal) {
            return self.archivos(a);
        }
        if let Some(a) = acciones::interpretar(texto.trim(), &normal) {
            if self.accion(a)? {
                return Ok(());
            }
        }
        if let Some(d) = diario::interpretar(texto.trim(), &normal) {
            return self.diario(d);
        }
        if let Some(r) = diario::convertir(&normal) {
            return self.decir(&r);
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
        for (i, r) in hallados.iter().enumerate() {
            self.al_chat(&format!("  {}) {}", i + 1, r.display()));
        }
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
        let opciones = self.cerebro.pensar(texto);
        let (intencion, seguridad) = opciones[0];
        let ventaja = seguridad - opciones.get(1).map_or(0.0, |o| o.1);

        // La red no entiende negaciones: ante un «no ...» no propone acciones.
        let es_accion = matches!(
            intencion,
            Intencion::Abrir | Intencion::Buscar | Intencion::Ordenar | Intencion::Deshacer
        );
        if es_accion && normalizar(texto).split_whitespace().next() == Some("no") {
            return self.decir("Perfecto, no hago nada.");
        }
        let dudosa = seguridad < SEGURIDAD_MINIMA || ventaja < VENTAJA_MINIMA;
        // En modo charla, lo que no es un pedido de la compu se conversa con la API.
        if self.modo_charla
            && (dudosa
                || matches!(
                    intencion,
                    Intencion::Saber
                        | Intencion::Nada
                        | Intencion::Saludo
                        | Intencion::Estado
                        | Intencion::Gracias
                        | Intencion::Despedida
                        | Intencion::Identidad
                        | Intencion::Chiste
                        | Intencion::Queja
                        | Intencion::Internet
                        | Intencion::Animo
                ))
        {
            return self.charlar_api(texto);
        }
        if dudosa {
            return self.ensenar(texto);
        }
        self.actuar(texto, intencion, seguridad)
    }

    /// Hace lo que corresponde a una intención ya decidida.
    fn actuar(&mut self, texto: &str, intencion: Intencion, seguridad: f32) -> io::Result<()> {
        let es_accion = matches!(
            intencion,
            Intencion::Abrir | Intencion::Buscar | Intencion::Ordenar | Intencion::Deshacer
        );
        match intencion {
            Intencion::Capacidades => self.ayuda(),
            Intencion::Saber => self.saber_api(texto, false),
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
            // Si está muy segura de que no es un pedido, no insiste.
            Intencion::Nada if seguridad >= 0.8 => {
                self.no_entendida(texto);
                self.decir("Eso no lo sé hacer.")
            }
            Intencion::Nada => {
                self.decir("Eso me parece que no lo sé hacer.")?;
                self.ensenar(texto)
            }
            Intencion::Ir
            | Intencion::Listar
            | Intencion::Pesar
            | Intencion::CarpetaNueva
            | Intencion::ArchivoNuevo
            | Intencion::Sistema
            | Intencion::Donde
            | Intencion::Nota
            | Intencion::Temporizador
            | Intencion::Clave
            | Intencion::Web
            | Intencion::Proyecto => self.rellenar(texto, intencion),
            accion
                if es_accion
                    && completar(texto, accion).is_none()
                    && accion != Intencion::Deshacer =>
            {
                self.rellenar(texto, accion)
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

    /// Corre una frase por las reglas. Si ninguna la entiende, lo dice (no vuelve a la red).
    fn por_reglas(&mut self, frase: &str) -> io::Result<()> {
        let normal = normalizar(frase.trim());
        if let Some(a) = acciones::interpretar(frase.trim(), &normal) {
            if self.accion(a)? {
                return Ok(());
            }
        }
        if let Some(d) = diario::interpretar(frase.trim(), &normal) {
            return self.diario(d);
        }
        match orden::interpretar(frase) {
            Orden::Desconocida => self.decir(&format!(
                "No pude con «{}». Probá escribirlo completo, por ejemplo «andá a descargas».",
                frase.trim()
            )),
            o => self.ejecutar(o),
        }
    }

    /// Si falta el dato, lo pregunta; después arma una frase que las reglas entienden.
    fn con_dato(&mut self, dato: &str, pregunta: &str, prefijo: &str) -> io::Result<()> {
        let mut dato = dato.to_string();
        if dato.is_empty() {
            if !self.conversando {
                return self.decir(pregunta.trim_end());
            }
            dato = self.preguntar(pregunta)?.unwrap_or_default();
            if dato.trim().is_empty() {
                return self.decir("Lo dejo ahí.");
            }
        }
        self.por_reglas(&format!("{prefijo} {dato}"))
    }

    /// Una intención clara, pero quizá sin el dato que hace falta: se lo pide.
    fn rellenar(&mut self, texto: &str, intencion: Intencion) -> io::Result<()> {
        let nombre = acciones::nombre_en(texto);
        let normal = normalizar(texto);
        let tiene = |xs: &[&str]| {
            normal
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| xs.contains(&w))
        };
        match intencion {
            Intencion::Ir => self.con_dato(
                &nombre,
                "¿A qué carpeta querés ir? (descargas, escritorio, un nombre...) ",
                "anda a",
            ),
            Intencion::Listar if nombre.is_empty() => self.por_reglas("que hay aca"),
            Intencion::Listar => self.por_reglas(&format!("que hay en {nombre}")),
            Intencion::Pesar if nombre.is_empty() => self.por_reglas("cuanto pesa esta carpeta"),
            Intencion::Pesar => self.por_reglas(&format!("cuanto pesa {nombre}")),
            Intencion::CarpetaNueva => self.con_dato(
                &nombre,
                "¿Cómo se va a llamar la carpeta? ",
                "crea una carpeta",
            ),
            Intencion::ArchivoNuevo => self.con_dato(
                &nombre,
                "¿Cómo se llama el archivo? (ej: notas.txt) ",
                "crea un archivo",
            ),
            Intencion::Donde => self.por_reglas("donde estoy"),
            Intencion::Abrir => self.con_dato(&nombre, "¿Qué querés abrir? ", "abri"),
            Intencion::Buscar => self.con_dato(&nombre, "¿Qué querés buscar? ", "busca"),
            Intencion::Ordenar => self.con_dato(
                &nombre,
                "¿Qué carpeta querés ordenar? (descargas, escritorio, documentos...) ",
                "ordena",
            ),
            Intencion::Sistema => {
                let frase = |t: &dyn Fn(&[&str]) -> bool| {
                    if t(&["ip", "red", "wifi", "internet"]) {
                        Some("mi ip")
                    } else if t(&["disco", "espacio", "almacenamiento"]) {
                        Some("espacio libre")
                    } else if t(&["ram", "memoria"]) {
                        Some("ram libre")
                    } else if t(&["proceso", "procesos", "corriendo", "tareas"]) {
                        Some("procesos")
                    } else if t(&["sistema", "windows", "linux", "version"]) {
                        Some("version del sistema")
                    } else if t(&["usuario", "quien"]) {
                        Some("quien soy")
                    } else if t(&["nombre", "compu", "pc", "equipo", "hostname"]) {
                        Some("como se llama mi compu")
                    } else {
                        None
                    }
                };
                if let Some(f) = frase(&tiene) {
                    return self.por_reglas(f);
                }
                if !self.conversando {
                    return self.decir("Decime qué querés ver: ip, disco, memoria, procesos, sistema, usuario o nombre.");
                }
                let r = self
                    .preguntar(
                        "¿Qué querés ver? ip, disco, memoria, procesos, sistema, usuario, nombre: ",
                    )?
                    .map(|r| normalizar(&r))
                    .unwrap_or_default();
                let tiene2 = |xs: &[&str]| {
                    r.split(|c: char| !c.is_alphanumeric())
                        .any(|w| xs.contains(&w))
                };
                match frase(&tiene2) {
                    Some(f) => self.por_reglas(f),
                    None => self.decir("Eso no lo tengo. Lo dejo ahí."),
                }
            }
            Intencion::Nota => {
                let directa = texto
                    .split_once(':')
                    .and_then(|(_, t)| diario::limpiar_nota(t));
                let nota = match directa {
                    Some(n) => n,
                    None if !self.conversando => {
                        return self.decir("Decime qué anoto: «anotá comprar pan».")
                    }
                    None => match self
                        .preguntar("¿Qué anoto? ")?
                        .and_then(|r| diario::limpiar_nota(&r))
                    {
                        Some(n) => n,
                        None => return self.decir("Lo dejo ahí."),
                    },
                };
                self.diario(Diario::NotaNueva(nota))
            }
            Intencion::Temporizador => {
                let segundos = match diario::tiempo(&normal) {
                    Some((s, _)) => s,
                    None if !self.conversando => {
                        return self.decir("Decime de cuánto: «temporizador de 10 minutos».")
                    }
                    None => {
                        let r = self
                            .preguntar("¿De cuánto tiempo? (ej: 10 minutos, media hora) ")?
                            .unwrap_or_default();
                        match diario::tiempo(&normalizar(&r)) {
                            Some((s, _)) => s,
                            None => return self.decir("No entendí el tiempo. Lo dejo ahí."),
                        }
                    }
                };
                if segundos > diario::MAX_SEGUNDOS {
                    return self.decir("El máximo es 24 horas.");
                }
                self.diario(Diario::Temporizador {
                    segundos,
                    aviso: "Se cumplió el tiempo".into(),
                })
            }
            Intencion::Clave => {
                let frase = format!("generame una contraseña {texto}");
                match diario::interpretar(&frase, &normalizar(&frase)) {
                    Some(d) => self.diario(d),
                    None => self.diario(Diario::Clave {
                        largo: 16,
                        numeros: false,
                        simbolos: true,
                    }),
                }
            }
            Intencion::Web => {
                if !self.conversando {
                    return self.decir(
                        "Decime el sitio o qué buscar: «abrí youtube», «buscá recetas en google».",
                    );
                }
                let r = self
                    .preguntar("¿Qué sitio querés abrir, o qué querés buscar? ")?
                    .unwrap_or_default();
                if r.trim().is_empty() {
                    return self.decir("Lo dejo ahí.");
                }
                let abrir = format!("abri {r}");
                match diario::interpretar(&abrir, &normalizar(&abrir)) {
                    Some(d) => self.diario(d),
                    None => {
                        let b = format!("busca en google {r}");
                        match diario::interpretar(&b, &normalizar(&b)) {
                            Some(d) => self.diario(d),
                            None => self.decir("No pude armar eso."),
                        }
                    }
                }
            }
            Intencion::Proyecto => self.proyecto(texto),
            _ => Ok(()),
        }
    }

    /// Guarda la frase que no entendí, para el comando `reporte`.
    fn no_entendida(&self, texto: &str) {
        let Some(ruta) = archivo_datos("no_entendidas.txt") else {
            return;
        };
        if let Some(d) = ruta.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let ahora = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(ruta)
        {
            let limpio: String = texto
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(300)
                .collect();
            let _ = writeln!(f, "{ahora}|{limpio}");
        }
    }

    /// Las últimas frases que no entendí: sirven para saber qué enseñarle.
    fn reporte(&mut self) -> io::Result<()> {
        let texto = archivo_datos("no_entendidas.txt")
            .and_then(|r| std::fs::read_to_string(r).ok())
            .unwrap_or_default();
        let frases: Vec<&str> = texto
            .lines()
            .filter_map(|l| l.split_once('|').map(|p| p.1))
            .collect();
        if frases.is_empty() {
            return self.decir("No tengo frases sin entender guardadas. ¡Bien!");
        }
        let desde = frases.len().saturating_sub(20);
        for (i, f) in frases.iter().enumerate().skip(desde) {
            self.decir(&format!("  {:>3}  {f}", i + 1))?;
        }
        let donde = archivo_datos("no_entendidas.txt")
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.decir(&format!(
            "{} frases en total. Archivo: {donde}\nPasame ese archivo y las uso para enseñarle a entender más.",
            frases.len()
        ))
    }

    fn ensenar(&mut self, texto: &str) -> io::Result<()> {
        self.no_entendida(texto);
        if !self.conversando {
            return self.decir("No entendí.");
        }
        self.decir("Enseñame: ¿qué querías? (número o nombre)")?;
        for fila in OPCIONES_ENSENAR.chunks(3) {
            let linea: Vec<String> = fila
                .iter()
                .map(|(n, etiqueta, _)| format!("{:>2}) {etiqueta:<22}", n))
                .collect();
            self.decir(&format!("  {}", linea.join("")))?;
        }
        let respuesta = self
            .preguntar("Elegí (Enter = saltear; «1 paint» = abrir paint): ")?
            .map(|r| normalizar(&r))
            .unwrap_or_default();
        // «1 paint»: la intención y, de paso, qué abrir.
        let (clave, objetivo) = respuesta
            .split_once(' ')
            .unwrap_or((respuesta.as_str(), ""));
        if matches!(clave, "1" | "abrir") && !objetivo.is_empty() {
            if let Err(e) = self.cerebro.aprender(texto, Intencion::Abrir) {
                self.decir(&format!("No pude guardarlo: {e}"))?;
            } else {
                self.decir("Anotado, lo aprendo.")?;
            }
            return self.abrir(objetivo);
        }
        if respuesta.is_empty() {
            return self.decir("Lo dejo ahí.");
        }
        let numero = respuesta.parse::<usize>().ok();
        let elegida = OPCIONES_ENSENAR
            .iter()
            .find(|(n, _, _)| Some(*n) == numero)
            .map(|o| o.2)
            .or_else(|| {
                ALIAS_ENSENAR
                    .iter()
                    .find(|(p, _)| *p == respuesta)
                    .map(|(_, i)| *i)
            })
            .or_else(|| {
                cerebro::TODAS
                    .iter()
                    .find(|t| t.1 == respuesta)
                    .map(|t| t.0)
            });
        match elegida {
            Some(i) => self.confirmada(texto, i),
            None => self.decir("Esa opción no la conozco, lo dejo ahí."),
        }
    }

    /// Guarda el ejemplo y, si puede completar los datos, actúa.
    fn confirmada(&mut self, texto: &str, intencion: Intencion) -> io::Result<()> {
        match self.cerebro.aprender(texto, intencion) {
            Ok(()) => self.decir("Anotado, lo aprendo.")?,
            Err(e) => self.decir(&format!("No pude guardarlo: {e}"))?,
        }
        match intencion {
            Intencion::Nada => Ok(()),
            Intencion::Abrir | Intencion::Buscar | Intencion::Ordenar => {
                match completar(texto, intencion) {
                    Some(orden) => self.ejecutar(orden),
                    None => self.rellenar(texto, intencion),
                }
            }
            Intencion::Deshacer => match completar(texto, intencion) {
                Some(orden) => self.ejecutar(orden),
                None => self.ejecutar(Orden::Deshacer(None)),
            },
            otra => self.actuar(texto, otra, 1.0),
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
        self.decir("Manejo tu compu y te ayudo en el día a día. Nunca borro ni piso nada.")?;
        self.decir(
            "Carpetas:  «andá a descargas», «subí un nivel», «dónde estoy», «qué hay acá»,",
        )?;
        self.decir("           «cuánto pesa esta carpeta», «creá una carpeta Fotos», «ordená el escritorio»")?;
        self.decir("Archivos:  «creá un archivo notas.txt con el texto hola», «abrí notas.txt», «buscá el zip de mods»")?;
        self.decir("Programas: «abrí paint», «abrí la calculadora»")?;
        self.decir(
            "Mover:     «copiá foto.jpg a Fotos», «movelo a Docs», «renombrá a.pdf como b.pdf»,",
        )?;
        self.decir("           «lo último que descargué», «archivos de más de 500 mb» (pido confirmar antes)")?;
        self.decir("Útiles:    «comprimí fotos», «descomprimí x.zip», «copiá la ruta», «qué tengo copiado»,")?;
        self.decir(
            "           «abrí notas.txt con el bloc de notas», «mostrame x.pdf en el explorador»,",
        )?;
        self.decir("           «iniciá con windows» (arranca oculta; Ctrl+Alt+V la trae)")?;
        self.decir("Charla:    «charla» manda lo que no sea un pedido a la API; «basta de charla» la apaga")?;
        self.decir("Recordar:  «recordame mañana a las 9 llamar al banco», «recordatorios», «cancelá el recordatorio 1»")?;
        self.decir("Sistema:   «mi ip», «espacio libre», «ram libre», «procesos», «cómo se llama mi compu»")?;
        self.decir("Día a día: «anotá comprar pan», «mis notas», «temporizador de 10 minutos»,")?;
        self.decir("           «recordame en media hora de sacar la pizza», «generame una contraseña de 20»,")?;
        self.decir("           «abrí youtube», «buscá recetas en google», «10 km en millas», «cuánto es 12 por 7»")?;
        self.decir("Segundo plano: «segundo plano» oculta la ventana; Ctrl+Alt+V la trae de vuelta (Windows).")?;
        self.decir("Con IA (opcional, por FreeLLMAPI): preguntas generales y «haceme un proyecto de una página web».")?;
        self.decir("voz            decir mis respuestas en voz alta con tu sintetizador «voz»")?;
        self.decir(
            "api            conectar o probar FreeLLMAPI;  ia <pregunta>  se la hace directo",
        )?;
        self.decir("pensa <frase>  muestra qué opina la red neuronal")?;
        self.decir("corregir       enseñarle de nuevo la última frase dudosa")?;
        self.decir("aprendido      lo que me enseñaste;  olvidar  quita lo último")?;
        self.decir("apps [texto]   aplicaciones que conozco;  indexar  acelera las búsquedas")?;
        self.decir("reporte        frases que no entendí (para enseñarme)")?;
        self.decir("info / medir   datos del sistema y consumo;  salir  termina")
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

pub fn hace(edad: std::time::Duration) -> String {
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

/// Abreviaturas de chat: «q hay aqui» → «que hay aca».
fn expandir(texto: &str) -> String {
    colapsar_repeticiones(texto)
        .split_whitespace()
        .map(|w| match normalizar(w).as_str() {
            "q" => "que",
            "xq" | "pq" => "porque",
            "aqui" | "aki" | "aca" => "aca",
            _ => w,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lo que se puede elegir al corregir: (número, etiqueta, intención).
const OPCIONES_ENSENAR: &[(usize, &str, Intencion)] = &[
    (1, "abrir un programa", Intencion::Abrir),
    (2, "buscar un archivo", Intencion::Buscar),
    (3, "ordenar una carpeta", Intencion::Ordenar),
    (4, "deshacer", Intencion::Deshacer),
    (5, "ir a una carpeta", Intencion::Ir),
    (6, "ver qué hay", Intencion::Listar),
    (7, "cuánto pesa", Intencion::Pesar),
    (8, "crear carpeta", Intencion::CarpetaNueva),
    (9, "crear archivo", Intencion::ArchivoNuevo),
    (10, "datos de la PC", Intencion::Sistema),
    (11, "anotar", Intencion::Nota),
    (12, "temporizador", Intencion::Temporizador),
    (13, "contraseña", Intencion::Clave),
    (14, "sitio o búsqueda web", Intencion::Web),
    (15, "armar un proyecto", Intencion::Proyecto),
    (16, "hablar / preguntar", Intencion::Saber),
    (17, "saludo", Intencion::Saludo),
    (18, "gracias", Intencion::Gracias),
    (19, "despedida", Intencion::Despedida),
    (20, "ánimo / me siento mal", Intencion::Animo),
    (21, "queja", Intencion::Queja),
    (22, "quién sos", Intencion::Identidad),
    (23, "qué sabés hacer", Intencion::Capacidades),
    (24, "hora", Intencion::Hora),
    (25, "fecha", Intencion::Fecha),
    (26, "cuenta", Intencion::Calculo),
    (27, "nada de eso", Intencion::Nada),
];

/// Palabras sueltas que también valen al corregir.
const ALIAS_ENSENAR: &[(&str, Intencion)] = &[
    ("hablar", Intencion::Saber),
    ("charla", Intencion::Saber),
    ("charlar", Intencion::Saber),
    ("pregunta", Intencion::Saber),
    ("preguntar", Intencion::Saber),
    ("conversar", Intencion::Saber),
    ("ayuda", Intencion::Capacidades),
    ("ir", Intencion::Ir),
    ("carpeta", Intencion::CarpetaNueva),
    ("archivo", Intencion::ArchivoNuevo),
    ("contrasena", Intencion::Clave),
    ("recordar", Intencion::Temporizador),
    ("aviso", Intencion::Temporizador),
    ("anotar", Intencion::Nota),
    ("internet", Intencion::Web),
    ("sitio", Intencion::Web),
    ("peso", Intencion::Pesar),
    ("ver", Intencion::Listar),
    ("nada", Intencion::Nada),
    ("ninguna", Intencion::Nada),
];

/// Abre `chat/chatN.log` (N = el siguiente número libre). Nunca pisa uno existente.
fn abrir_chat() -> Option<std::fs::File> {
    let carpeta = archivo_datos("chat")?;
    std::fs::create_dir_all(&carpeta).ok()?;
    let mayor = std::fs::read_dir(&carpeta)
        .ok()?
        .filter_map(|e| {
            let n = e.ok()?.file_name().to_string_lossy().into_owned();
            n.strip_prefix("chat")?
                .strip_suffix(".log")?
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(carpeta.join(format!("chat{}.log", mayor + 1)))
        .ok()?;
    let ahora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let _ = writeln!(f, "# conversación iniciada (unix {ahora})");
    Some(f)
}

/// «holaaaa» → «hola», «nooooo» → «no»: ninguna palabra real repite 3 veces una letra
/// (salvo «www», que se respeta; los números y signos no se tocan).
fn colapsar_repeticiones(texto: &str) -> String {
    let c: Vec<char> = texto.chars().collect();
    let mut salida = String::with_capacity(texto.len());
    let mut i = 0;
    while i < c.len() {
        let mut j = i;
        while j < c.len() && c[j] == c[i] {
            j += 1;
        }
        let racha = j - i;
        if racha >= 3 && c[i].is_alphabetic() && !c[i].eq_ignore_ascii_case(&'w') {
            salida.push(c[i]);
        } else {
            salida.extend(&c[i..j]);
        }
        i = j;
    }
    salida
}

#[cfg(test)]
mod pruebas_texto {
    use super::*;

    #[test]
    fn colapsa_letras_repetidas() {
        assert_eq!(colapsar_repeticiones("holaaaa que taaal"), "hola que tal");
        assert_eq!(colapsar_repeticiones("Nooooooo!!!!"), "No!!!!");
        assert_eq!(
            colapsar_repeticiones("www.google.com 1000 llamada"),
            "www.google.com 1000 llamada"
        );
    }
}
