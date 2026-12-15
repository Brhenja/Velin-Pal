//! Lo de todos los días (notas, avisos, contraseñas, webs) y la conexión con FreeLLMAPI.

use crate::api::{self, Config};
use crate::diario::{self, Diario};
use crate::hacer::registrar;
use crate::{acciones, plataforma, Pal};
use std::fs;
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub fn avisos_activos() -> usize {
    AVISOS_ACTIVOS.load(Ordering::SeqCst)
}

static AVISOS_ACTIVOS: AtomicUsize = AtomicUsize::new(0);
const MAX_AVISOS: usize = 10;

fn duracion(s: u64) -> String {
    let (h, m, seg) = (s / 3600, s % 3600 / 60, s % 60);
    let mut p = Vec::new();
    if h > 0 {
        p.push(format!("{h} h"));
    }
    if m > 0 {
        p.push(format!("{m} min"));
    }
    if seg > 0 || p.is_empty() {
        p.push(format!("{seg} s"));
    }
    p.join(" ")
}

impl<E: BufRead, S: Write> Pal<E, S> {
    pub fn diario(&mut self, d: Diario) -> io::Result<()> {
        match d {
            Diario::NotaNueva(t) => match diario::guardar_nota(&t) {
                Ok(()) => {
                    registrar("nota", "nota agregada", "ok");
                    self.decir("Anotado.")
                }
                Err(e) => self.decir(&format!("No pude guardar la nota: {e}")),
            },
            Diario::NotasVer => {
                let notas = diario::leer_notas();
                if notas.is_empty() {
                    return self.decir("Todavía no anotaste nada. Decime «anotá comprar pan».");
                }
                let desde = notas.len().saturating_sub(15);
                for (i, n) in notas.iter().enumerate().skip(desde) {
                    self.decir(&format!("  {:>3}  {n}", i + 1))?;
                }
                self.decir(&format!(
                    "{} notas (están en notas.txt, en la carpeta de datos; yo solo agrego, no borro).",
                    notas.len()
                ))
            }
            Diario::Temporizador { segundos, aviso } => {
                if AVISOS_ACTIVOS.load(Ordering::SeqCst) >= MAX_AVISOS {
                    return self.decir("Ya hay demasiados avisos activos.");
                }
                AVISOS_ACTIVOS.fetch_add(1, Ordering::SeqCst);
                let texto = aviso.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(segundos));
                    // Un solo write para que no se mezcle con otra salida.
                    let _ = io::stdout()
                        .write_all(format!("\n\x07*** AVISO: {texto} ***\n> ").as_bytes());
                    let _ = io::stdout().flush();
                    plataforma::despertar();
                    AVISOS_ACTIVOS.fetch_sub(1, Ordering::SeqCst);
                });
                registrar("aviso", &format!("en {segundos} s"), "programado");
                self.decir(&format!(
                    "Listo, te aviso en {}. (Tengo que seguir abierto para avisarte.)",
                    duracion(segundos)
                ))
            }
            Diario::Clave {
                largo,
                numeros,
                simbolos,
            } => match diario::generar_clave(largo, numeros, simbolos) {
                Some(c) => {
                    registrar("clave", &format!("generada de {largo}"), "ok");
                    self.decir(&c)?;
                    self.decir("(La generé con el aleatorio del sistema. No la guardo en ningún lado: copiala ahora.)")
                }
                None => self.decir("No pude conseguir números aleatorios del sistema."),
            },
            Diario::Url { url, que } => {
                if !diario::url_segura(&url) {
                    return self.decir("Esa dirección no me parece segura, no la abro.");
                }
                match plataforma::abrir_url(&url) {
                    Ok(()) => {
                        registrar("web", &url, "abierta");
                        self.decir(&format!("Abriendo {que} en el navegador."))
                    }
                    Err(e) => {
                        registrar("web", &url, &format!("falló: {e}"));
                        self.decir(&format!("No pude abrir el navegador: {e}"))
                    }
                }
            }
        }
    }

    /// Oculta la ventana y queda esperando Ctrl+Alt+V (casi sin consumo).
    pub fn segundo_plano(&mut self) -> io::Result<()> {
        if !self.conversando {
            return self.decir("El segundo plano es para el modo conversación.");
        }
        self.decir(
            "Me quedo de fondo. Para traerme de vuelta: Ctrl+Alt+V (o salta un aviso). \
             Si usás Windows Terminal en vez de la consola clásica, la ventana puede no ocultarse.",
        )?;
        self.salida.flush()?;
        registrar("segundo plano", "inicio", "ok");
        match plataforma::segundo_plano() {
            Ok(()) => {
                registrar("segundo plano", "vuelta", "ok");
                self.decir("Acá estoy de nuevo.")
            }
            Err(e) => self.decir(&format!("No pude: {e}")),
        }
    }

    // ----------------------------------------------------------------- API

    pub fn api_comando(&mut self, resto: &str) -> io::Result<()> {
        match resto {
            "" | "estado" => match api::leer_config() {
                Some(c) => self.decir(&format!(
                    "API configurada en {}. «api probar» la prueba, «api configurar» la cambia, «api apagar» la desactiva.",
                    c.url
                )),
                None => self.decir(
                    "La API no está configurada. Es opcional: sirve para preguntas generales y para armar proyectos.\n\
                     1) Instalá y arrancá FreeLLMAPI (https://github.com/tashfeenahmed/freellmapi), que queda en http://localhost:3001.\n\
                     2) Copiá su clave unificada (empieza con freellmapi-).\n\
                     3) Escribí «api configurar».\n\
                     Ojo: FreeLLMAPI reparte tus preguntas entre servicios gratuitos de terceros; no le pidas nada privado.",
                ),
            },
            "configurar" => {
                if !self.conversando {
                    return self.decir("Configurala en modo conversación: ejecutá Velin Pal sin argumentos.");
                }
                let url = self
                    .preguntar(&format!("Dirección del servidor (Enter = {}): ", api::URL_PREDETERMINADA))?
                    .unwrap_or_default();
                // Si pegó la clave en lugar de la dirección, la tomo como clave.
                let (url, clave_pegada) = if url.starts_with("freellmapi-") {
                    (api::URL_PREDETERMINADA.to_string(), Some(url))
                } else if url.is_empty() {
                    (api::URL_PREDETERMINADA.to_string(), None)
                } else {
                    (url, None)
                };
                if let Err(e) = api::destino(&url) {
                    return self.decir(&e);
                }
                let clave = match clave_pegada {
                    Some(c) => c,
                    None => self.preguntar("Clave (freellmapi-...): ")?.unwrap_or_default(),
                };
                if !api::clave_valida(&clave) {
                    return self.decir("La clave tiene caracteres raros o está vacía. No guardé nada.");
                }
                match api::guardar_config(&Config { url: url.trim().trim_end_matches('/').into(), clave }) {
                    Ok(()) => {
                        registrar("api", "configurada", "ok");
                        self.decir("Guardada. Probala con «api probar».")
                    }
                    Err(e) => self.decir(&format!("No pude guardarla: {e}")),
                }
            }
            "probar" => {
                let Some(c) = api::leer_config() else {
                    return self.decir("Primero configurala: «api configurar».");
                };
                self.decir("Probando…")?;
                match api::consultar(&c, "Respondé solo con la palabra OK.", "Probando conexión.", 10) {
                    Ok(r) => self.decir(&format!(
                        "Funciona. Respuesta: {}{}",
                        r.texto.chars().take(60).collect::<String>(),
                        r.via.map(|v| format!(" (vía {v})")).unwrap_or_default()
                    )),
                    Err(e) => self.decir(&e),
                }
            }
            "apagar" => match api::apagar() {
                Ok(()) => self.decir("API desactivada (la clave ya no se usa)."),
                Err(e) => self.decir(&e),
            },
            _ => self.decir("Opciones: «api», «api configurar», «api probar», «api apagar»."),
        }
    }

    pub fn saber_api(&mut self, texto: &str, directa: bool) -> io::Result<()> {
        let Some(c) = api::leer_config() else {
            return self.decir(
                "Eso es una pregunta general y yo me dedico a manejar tu compu. \
                 Si querés que pueda contestarlas, conectame a FreeLLMAPI (escribí «api»).",
            );
        };
        if !directa {
            if !self.conversando {
                return self.decir(
                    "Parece una pregunta general. Para mandarla a la API usá: ia <tu pregunta>",
                );
            }
            if !self.si("Parece una pregunta general. ¿Se la mando a la API? Va a servicios gratuitos de terceros. (s/n) ")? {
                return self.decir("Bueno, no la mando. (Si querés preguntarle a la API directo: «ia <pregunta>».)");
            }
        }
        self.decir("Consultando la API…")?;
        match api::consultar(&c, api::SISTEMA_PREGUNTA, texto, 500) {
            Ok(r) => {
                registrar("api-pregunta", "consulta enviada", "ok");
                self.decir(&r.texto)?;
                self.decir(&format!(
                    "(Respuesta de la API{}; puede equivocarse.)",
                    r.via.map(|v| format!(", vía {v}")).unwrap_or_default()
                ))
            }
            Err(e) => {
                registrar("api-pregunta", "consulta enviada", &format!("falló: {e}"));
                self.decir(&e)
            }
        }
    }

    pub fn proyecto(&mut self, descripcion: &str) -> io::Result<()> {
        let Some(c) = api::leer_config() else {
            return self.decir(
                "Para armar proyectos necesito la API (FreeLLMAPI). Escribí «api» y te explico cómo conectarla.",
            );
        };
        // Siempre en «Proyectos», dentro de tu carpeta de usuario.
        let Some(base) =
            plataforma::carpeta(crate::orden::Carpeta::Personal).map(|p| p.join("Proyectos"))
        else {
            return self.decir("No encuentro tu carpeta de usuario.");
        };
        if acciones::es_de_sistema(&base) {
            return self
                .decir("Tu carpeta de usuario parece una carpeta del sistema; no creo nada ahí.");
        }
        self.decir("Armando el proyecto con la API… (puede tardar un poco)")?;
        let respuesta = api::consultar(&c, api::SISTEMA_PROYECTO, descripcion, 6000);
        let p = match respuesta.and_then(|r| api::leer_proyecto(&r.texto)) {
            Ok(p) => p,
            Err(e) => {
                registrar("proyecto", "pedido a la API", &format!("falló: {e}"));
                return self.decir(&format!("No pude armarlo: {e}"));
            }
        };
        self.decir(&format!(
            "Propone la carpeta «{}» con estos archivos:",
            p.nombre
        ))?;
        for (ruta, cont) in &p.archivos {
            self.decir(&format!(
                "  {ruta}  ({})",
                acciones::humano(cont.len() as u64)
            ))?;
        }
        self.decir(&format!("Se crearía dentro de {}", base.display()))?;
        if !self.conversando {
            return self.decir(
                "Para crearlo, usá Velin Pal en modo conversación (así te pregunto antes).",
            );
        }
        if !self
            .si("¿Lo creo? Es código generado por una IA: revisalo antes de ejecutarlo. (s/n) ")?
        {
            registrar("proyecto", &p.nombre, "cancelado");
            return self.decir("Bueno, no creo nada.");
        }
        // Carpeta nueva: si el nombre existe, se agrega un número. Nada se pisa.
        if let Err(e) = fs::create_dir_all(&base) {
            return self.decir(&format!("No pude crear {}: {e}", base.display()));
        }
        let mut carpeta = base.join(&p.nombre);
        let mut n = 2;
        loop {
            match fs::create_dir(&carpeta) {
                Ok(()) => break,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 100 => {
                    carpeta = base.join(format!("{}-{n}", p.nombre));
                    n += 1;
                }
                Err(e) => return self.decir(&format!("No pude crear la carpeta: {e}")),
            }
        }
        let mut hechos = 0;
        for (ruta, cont) in &p.archivos {
            let destino = ruta.split('/').fold(carpeta.clone(), |a, p| a.join(p));
            if let Some(padre) = destino.parent() {
                if let Err(e) = fs::create_dir_all(padre) {
                    self.decir(&format!("No pude crear la subcarpeta de {ruta}: {e}"))?;
                    continue;
                }
            }
            let r = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destino)
                .and_then(|mut f| f.write_all(cont.as_bytes()));
            match r {
                Ok(()) => {
                    hechos += 1;
                    registrar("proyecto-archivo", &destino.to_string_lossy(), "creado");
                }
                Err(e) => self.decir(&format!("No pude crear {ruta}: {e}"))?,
            }
        }
        self.decir(&format!(
            "Listo: {hechos} de {} archivos en {}",
            p.archivos.len(),
            carpeta.display()
        ))?;
        Ok(())
    }
}
