//! Lo de todos los días (notas, avisos, contraseñas, webs) y la conexión con FreeLLMAPI.

use crate::api::{self, Config};
use crate::diario::{self, Diario};
use crate::hacer::registrar;
use crate::{acciones, plataforma, Pal};
use std::fs;
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Revisa cada tanto si venció algún recordatorio y lo avisa (casi sin consumo).
pub fn vigilar_recordatorios() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(20));
        for r in crate::recordatorios::vencidos() {
            let _ = io::stdout()
                .write_all(format!("\n\x07*** RECORDATORIO: {} ***\n> ", r.texto).as_bytes());
            let _ = io::stdout().flush();
            crate::voz::decir_siempre(&format!("Recordatorio. {}", r.texto));
            registrar("recordatorio", &format!("{} avisado", r.id), "ok");
            plataforma::despertar();
        }
    });
}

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
        match d.clone() {
            Diario::NotaNueva(t) => match diario::guardar_nota(&t) {
                Ok(()) => {
                    registrar("nota", "nota agregada", "ok");
                    self.decir("Anotado.")
                }
                Err(e) => self.decir(&format!("No pude guardar la nota: {e}")),
            },
            Diario::NotasVer | Diario::NotasPendientes | Diario::NotasBuscar(_) => {
                let notas = diario::leer_notas();
                let hechas = diario::leer_hechas();
                if notas.is_empty() {
                    return self.decir("Todavía no anotaste nada. Decime «anotá comprar pan».");
                }
                let solo_pendientes = matches!(d, Diario::NotasPendientes);
                let buscado: Vec<String> = match &d {
                    Diario::NotasBuscar(q) => {
                        q.split_whitespace().map(crate::orden::normalizar).collect()
                    }
                    _ => Vec::new(),
                };
                let mut mostradas = 0;
                let filtrando = solo_pendientes || !buscado.is_empty();
                let desde = if filtrando {
                    0
                } else {
                    notas.len().saturating_sub(15)
                };
                for (i, n) in notas.iter().enumerate().skip(desde) {
                    let hecha = hechas.contains(&(i + 1));
                    let normal = crate::orden::normalizar(n);
                    if (solo_pendientes && hecha)
                        || !buscado.iter().all(|w| normal.contains(w.as_str()))
                    {
                        continue;
                    }
                    mostradas += 1;
                    self.decir(&format!(
                        "  {:>3}  [{}] {n}",
                        i + 1,
                        if hecha { "x" } else { " " }
                    ))?;
                }
                if mostradas == 0 {
                    return self.decir("No encontré notas así.");
                }
                self.decir(&format!(
                    "{} notas en total, {} hechas. «marcá la nota 2 como hecha» la tacha (no se borra nada).",
                    notas.len(),
                    hechas.len()
                ))
            }
            Diario::Recordatorio { cuando, texto } => {
                match crate::recordatorios::agregar(cuando, &texto) {
                    Ok(id) => {
                        registrar("recordatorio", &format!("{id} programado"), "ok");
                        self.decir(&format!(
                        "Listo, te lo recuerdo el {}: {texto}. (Funciona mientras Velin Pal esté abierto o en segundo plano; si estaba cerrado, te lo muestro al abrirme.)",
                        crate::recordatorios::mostrar(cuando, crate::recordatorios::desfase_local())
                    ))
                    }
                    Err(e) => self.decir(&e),
                }
            }
            Diario::RecordatoriosVer => {
                let desfase = crate::recordatorios::desfase_local();
                let pendientes: Vec<_> = crate::recordatorios::leer()
                    .into_iter()
                    .filter(|r| !r.hecho)
                    .collect();
                if pendientes.is_empty() {
                    return self.decir("No tenés recordatorios pendientes. Probá «recordame mañana a las 9 llamar al banco».");
                }
                for r in pendientes {
                    self.decir(&format!(
                        "  {:>3}  {}  {}",
                        r.id,
                        crate::recordatorios::mostrar(r.cuando, desfase),
                        r.texto
                    ))?;
                }
                self.decir("«cancelá el recordatorio 2» lo saca de la lista (no se borra nada del archivo).")
            }
            Diario::RecordatorioCancelar(n) => {
                let hay = crate::recordatorios::leer()
                    .into_iter()
                    .any(|r| r.id == n && !r.hecho);
                if !hay {
                    return self.decir(&format!("No hay un recordatorio pendiente número {n}."));
                }
                match crate::recordatorios::cerrar(n) {
                    Ok(()) => {
                        registrar("recordatorio", &format!("{n} cancelado"), "ok");
                        self.decir("Listo, cancelado.")
                    }
                    Err(e) => self.decir(&e),
                }
            }
            Diario::NotaHecha(n) => match diario::marcar_hecha(n) {
                Ok(()) => {
                    registrar("nota", &format!("nota {n} hecha"), "ok");
                    self.decir(&format!("Listo, la nota {n} quedó marcada como hecha."))
                }
                Err(e) => self.decir(&e),
            },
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
                    crate::voz::decir_siempre(&format!("Aviso. {texto}"));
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
                    self.decir_privado(&c)?;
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

    /// Cómo arreglar «link.exe not found» al compilar Rust en Windows.
    pub fn ayuda_linker(&mut self) -> io::Result<()> {
        let zip = plataforma::carpeta(crate::orden::Carpeta::Descargas).and_then(|d| {
            fs::read_dir(d)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| {
                    let n = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    n.starts_with("llvm-mingw") && n.ends_with(".zip")
                })
        });
        self.decir("«link.exe not found» quiere decir que Rust usa el compilador de Microsoft y no está instalado. Dos caminos:")?;
        self.decir("A) Oficial (pesado, 2-3 GB): instalá «Build Tools for Visual Studio» con «Desarrollo para el escritorio con C++».")?;
        self.decir("B) Con llvm-mingw (liviano). En PowerShell:")?;
        match zip {
            Some(z) => {
                let base = z
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.decir(&format!("  (encontré {} en Descargas)", z.display()))?;
                self.decir(&format!("  Expand-Archive \"{}\" C:\\", z.display()))?;
                self.decir(&format!("  $env:Path += \";C:\\{base}\\bin\""))?;
            }
            None => {
                self.decir("  Bajá llvm-mingw (la versión x86_64 «ucrt») y descomprimila en C:\\")?;
                self.decir("  $env:Path += \";C:\\<carpeta-de-llvm-mingw>\\bin\"")?;
            }
        }
        self.decir("  rustup target add x86_64-pc-windows-gnu")?;
        self.decir(
            "  $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = \"x86_64-w64-mingw32-clang\"",
        )?;
        self.decir("  cargo run --target x86_64-pc-windows-gnu")?;
        self.decir("(Las variables de PowerShell valen solo para esa ventana. El camino B no lo probé en tu máquina.)")
    }

    pub fn activar_charla(&mut self, activar: bool) -> io::Result<()> {
        if !activar {
            self.modo_charla = false;
            self.historial.clear();
            return self.decir("Listo, vuelvo al modo comandos: solo hago pedidos de la compu.");
        }
        if api::leer_config().is_none() {
            return self.decir(
                "Para charlar necesito la API (FreeLLMAPI). Escribí «api» y te explico cómo conectarla.",
            );
        }
        if self.modo_charla {
            return self
                .decir("Ya estamos charlando. «basta de charla» para volver a los comandos.");
        }
        if self.conversando
            && !self.si(
                "En modo charla, todo lo que no sea un pedido de la compu se manda a la API \
                 (servicios gratuitos de terceros): no escribas nada privado. ¿Activo? (s/n) ",
            )?
        {
            return self.decir("Bueno, sigo en modo comandos.");
        }
        self.modo_charla = true;
        self.decir("Charla activada. Los pedidos de la compu los sigo haciendo yo. «basta de charla» la apaga.")
    }

    /// Una vuelta de la conversación con la API, con memoria de las últimas frases.
    pub fn charlar_api(&mut self, texto: &str) -> io::Result<()> {
        let Some(c) = api::leer_config() else {
            self.modo_charla = false;
            return self.decir("Se desconfiguró la API; vuelvo al modo comandos.");
        };
        self.historial.push(("user", texto.trim().to_string()));
        let desde = self.historial.len().saturating_sub(8);
        let mut mensajes: Vec<(&str, &str)> = vec![("system", api::SISTEMA_CHARLA)];
        mensajes.extend(
            self.historial[desde..]
                .iter()
                .map(|(r, t)| (*r, t.as_str())),
        );
        match api::consultar_mensajes(&c, &mensajes, 400) {
            Ok(r) => {
                registrar("charla-api", "consulta enviada", "ok");
                self.historial.push(("assistant", r.texto.clone()));
                self.decir(&r.texto)
            }
            Err(e) => {
                self.historial.pop();
                registrar("charla-api", "consulta enviada", &format!("falló: {e}"));
                self.decir(&e)
            }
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
                    None => self.preguntar_privado("Clave (freellmapi-...): ")?.unwrap_or_default(),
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
        if !directa && !self.modo_charla {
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
        self.ultimo_objeto = Some(carpeta.clone());
        self.como_correrlo(&p, &carpeta)
    }

    /// Dice cómo probar lo que se acaba de crear, según los archivos.
    fn como_correrlo(&mut self, p: &api::Proyecto, carpeta: &std::path::Path) -> io::Result<()> {
        let hay = |n: &str| p.archivos.iter().any(|(r, _)| r.eq_ignore_ascii_case(n));
        let termina = |e: &str| {
            p.archivos
                .iter()
                .any(|(r, _)| r.to_lowercase().ends_with(e))
        };
        let (cmd, nota): (&str, &str) = if hay("Cargo.toml") {
            (
                "cargo run",
                "Necesita Rust instalado. En Windows, si dice «link.exe not found», falta un enlazador (preguntame «arreglar linker»).",
            )
        } else if hay("package.json") {
            ("npm install && npm start", "Necesita Node.js.")
        } else if hay("requirements.txt") || termina(".py") {
            (
                "python main.py",
                "Necesita Python (ajustá el nombre del archivo principal si es otro).",
            )
        } else if hay("index.html") {
            (
                "",
                "Abrí index.html con el navegador: «abrí index.html» desde esa carpeta.",
            )
        } else {
            ("", "Revisá el README.md que trae para ver cómo usarlo.")
        };
        self.decir("Para probarlo:")?;
        self.decir(&format!("  cd \"{}\"", carpeta.display()))?;
        if !cmd.is_empty() {
            self.decir(&format!("  {cmd}"))?;
        }
        self.decir(nota)
    }
}
