//! Velin Pal: entiende pedidos con reglas y, cuando no alcanzan, con una red
//! neuronal propia que aprende de las correcciones.

mod apps;
mod buscar;
mod cerebro;
mod orden;
mod plataforma;
mod red;

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::time::Instant;

use cerebro::{Cerebro, Intencion};
use orden::{normalizar, Orden, Tipo};

/// Por debajo de esta seguridad, pregunta en vez de proponer.
const SEGURIDAD_MINIMA: f32 = 0.45;

fn main() -> ExitCode {
    let inicio = Instant::now();
    let argumentos: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let memoria = plataforma::carpeta_datos().map(|c| c.join("aprendido.txt"));
    let mut pal = Pal {
        cerebro: Cerebro::nuevo(memoria),
        inicio,
        entrada: io::stdin().lock(),
        salida: io::stdout(),
        conversando: argumentos.is_empty(),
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

struct Pal<E: BufRead, S: Write> {
    cerebro: Cerebro,
    inicio: Instant,
    entrada: E,
    salida: S,
    /// Falso si se pasó una sola orden por argumento: ahí no se pregunta nada.
    conversando: bool,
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

    fn conversar(&mut self) -> io::Result<()> {
        self.decir("Soy Velin Pal. Pedime algo (o escribí «ayuda» o «salir»).")?;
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
        if let Some(frase) = normalizar(texto).strip_prefix("pensa ") {
            return self.mostrar_pensamiento(frase);
        }
        match orden::interpretar(texto) {
            Orden::Desconocida => self.adivinar(texto),
            orden => self.ejecutar(orden),
        }
    }

    fn ejecutar(&mut self, orden: Orden) -> io::Result<()> {
        match orden {
            Orden::Ayuda => self.ayuda(),
            Orden::Info => self.info(),
            Orden::Medir => self.medir(),
            Orden::Salir => Ok(()),
            Orden::AbrirCarpeta(c) => {
                let Some(ruta) = plataforma::carpeta(c) else {
                    return self.decir(&format!("No encontré {}.", c.nombre()));
                };
                match plataforma::abrir_carpeta(&ruta) {
                    Ok(()) => self.decir(&format!("Abriendo {}.", c.nombre())),
                    Err(e) => self.decir(&format!("No pude abrirla: {e}")),
                }
            }
            Orden::AbrirAplicacion(nombre) => self.abrir(&nombre),
            Orden::Buscar { tipo, palabras } => self.buscar(&tipo, &palabras),
            Orden::Ordenar(c) => self.decir(&format!(
                "Entendí que querés ordenar {}, pero todavía no muevo archivos.",
                c.nombre()
            )),
            Orden::Deshacer(_) => {
                self.decir("Todavía no muevo archivos: no hay nada que deshacer.")
            }
            Orden::Rechazada => self.decir("No borro ni formateo nada."),
            Orden::Desconocida => self.decir("No entendí."),
        }
    }

    fn abrir(&mut self, nombre: &str) -> io::Result<()> {
        let apps = plataforma::aplicaciones();
        match apps::elegir(&apps, nombre).as_slice() {
            [] => self.decir(&format!("No encontré ninguna aplicación «{nombre}».")),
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

    fn buscar(&mut self, tipo: &Tipo, palabras: &[String]) -> io::Result<()> {
        let Some(raiz) = plataforma::carpeta(orden::Carpeta::Personal) else {
            return self.decir("No encontré tu carpeta personal.");
        };
        self.decir("Buscando por nombre en tu carpeta personal...")?;
        self.salida.flush()?;
        let r = buscar::buscar(&raiz, tipo, palabras);
        for ruta in &r.rutas {
            self.decir(&format!("  {}", ruta.display()))?;
        }
        if r.rutas.is_empty() {
            self.decir("No encontré nada.")?;
        }
        if r.incompleto {
            self.decir("(Corté antes de terminar: probá con un nombre más preciso.)")?;
        }
        Ok(())
    }

    /// Las reglas no alcanzaron: opina la red neuronal.
    fn adivinar(&mut self, texto: &str) -> io::Result<()> {
        let normal = normalizar(texto);
        // La red no entiende negaciones: ante un «no ...» no propone acciones.
        let negado = normal.starts_with("no ordenes") || normal.starts_with("no abras");
        if negado {
            return self.decir("Perfecto, no hago nada.");
        }
        let (intencion, seguridad) = self.cerebro.pensar(texto)[0];
        if seguridad < SEGURIDAD_MINIMA {
            return self.ensenar(texto);
        }
        match intencion {
            Intencion::Saludo => self.decir("¡Buenas! ¿Qué hacemos?"),
            Intencion::Gracias => self.decir("¡De nada!"),
            Intencion::Identidad => self.decir(
                "Soy Velin Pal: corro en tu máquina, sin internet. Abro programas y busco \
                 archivos, y aprendo cómo hablás.",
            ),
            // Si está muy segura de que no es un pedido, no insiste.
            Intencion::Nada if seguridad >= 0.8 => self.decir("Eso no lo sé hacer."),
            Intencion::Nada => {
                self.decir("Eso me parece que no lo sé hacer.")?;
                self.ensenar(texto)
            }
            accion => {
                let verbo = match accion {
                    Intencion::Abrir => "abrir algo",
                    Intencion::Buscar => "buscar algo",
                    Intencion::Ordenar => "ordenar una carpeta",
                    _ => "deshacer",
                };
                if !self.conversando {
                    return self.decir(&format!("Creo que querés {verbo}."));
                }
                let aviso = format!(
                    "Creo que querés {verbo} ({:.0} % seguro). ¿Sí? (s/n) ",
                    seguridad * 100.0
                );
                match self.preguntar(&aviso)?.map(|r| normalizar(&r)).as_deref() {
                    Some("s" | "si") => self.confirmada(texto, accion),
                    Some("n" | "no") => self.ensenar(texto),
                    _ => self.decir("Lo dejo ahí."),
                }
            }
        }
    }

    fn ensenar(&mut self, texto: &str) -> io::Result<()> {
        if !self.conversando {
            return self.decir("No entendí.");
        }
        self.decir("Enseñame: ¿qué querías? 1) abrir  2) buscar  3) ordenar  4) deshacer")?;
        let intencion = match self
            .preguntar("5) charlar o nada  (Enter para saltear) ")?
            .as_deref()
        {
            Some("1") => Intencion::Abrir,
            Some("2") => Intencion::Buscar,
            Some("3") => Intencion::Ordenar,
            Some("4") => Intencion::Deshacer,
            Some("5") => Intencion::Nada,
            _ => return self.decir("Lo dejo ahí."),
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

    fn mostrar_pensamiento(&mut self, frase: &str) -> io::Result<()> {
        let antes = Instant::now();
        let opciones = self.cerebro.pensar(frase);
        let ms = antes.elapsed().as_secs_f64() * 1000.0;
        for (intencion, p) in opciones.iter().take(3) {
            let barra = "#".repeat((p * 30.0).round() as usize);
            let nombre = format!("{intencion:?}").to_lowercase();
            self.decir(&format!("{nombre:10} {:3.0} % {barra}", p * 100.0))?;
        }
        self.decir(&format!("({ms:.0} ms)"))
    }

    fn ayuda(&mut self) -> io::Result<()> {
        self.decir("Probá: «abrí paint», «buscá el zip de mods», «abrí descargas».")?;
        self.decir("Si hablás de otra forma, intento adivinar y aprendo de tu respuesta.")?;
        self.decir("pensa <frase>  muestra qué opina la red neuronal")?;
        self.decir("info           datos del sistema y dónde guardo lo aprendido")?;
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
        if let Some(ruta) = self.cerebro.memoria().map(|r| r.display().to_string()) {
            self.decir(&format!("Lo aprendido está en: {ruta}"))?;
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

/// La red dice *qué* hacer; acá se saca *sobre qué*.
fn completar(texto: &str, intencion: Intencion) -> Option<Orden> {
    let normal = normalizar(texto);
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
        Intencion::Abrir => carpeta.map(Orden::AbrirCarpeta).or_else(|| {
            apps::mencionada(&plataforma::aplicaciones(), texto).map(Orden::AbrirAplicacion)
        }),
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
