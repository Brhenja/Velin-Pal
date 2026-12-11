//! Velin Pal, etapa 0: esqueleto de la terminal y medición de recursos.

mod orden;
mod plataforma;

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::time::Instant;

use orden::Orden;

fn main() -> ExitCode {
    let inicio = Instant::now();
    let argumentos: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();

    let resultado = if argumentos.is_empty() {
        interactivo(inicio)
    } else {
        una_orden(&argumentos.join(" "), inicio)
    };

    match resultado {
        Ok(codigo) => codigo,
        // Si se corta la salida (por ejemplo, al usar `| head`), no es un error.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "Error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn una_orden(texto: &str, inicio: Instant) -> io::Result<ExitCode> {
    let orden = orden::interpretar(texto);
    ejecutar(&orden, inicio, &mut io::stdout())?;
    Ok(match orden {
        Orden::Desconocida => ExitCode::from(2),
        _ => ExitCode::SUCCESS,
    })
}

fn interactivo(inicio: Instant) -> io::Result<ExitCode> {
    let mut entrada = io::stdin().lock();
    let mut salida = io::stdout();
    let mut linea = Vec::new();

    writeln!(salida, "Velin Pal. Escribí «ayuda» o «salir».")?;
    loop {
        write!(salida, "> ")?;
        salida.flush()?;

        linea.clear();
        // Acá el proceso queda bloqueado esperando: no consume CPU.
        if entrada.read_until(b'\n', &mut linea)? == 0 {
            break;
        }

        let texto = String::from_utf8_lossy(&linea);
        if texto.trim().is_empty() {
            continue;
        }
        let orden = orden::interpretar(&texto);
        if orden == Orden::Salir {
            break;
        }
        ejecutar(&orden, inicio, &mut salida)?;
    }
    Ok(ExitCode::SUCCESS)
}

fn ejecutar(orden: &Orden, inicio: Instant, salida: &mut impl Write) -> io::Result<()> {
    match orden {
        Orden::Ayuda => {
            writeln!(salida, "ayuda  muestra esto")?;
            writeln!(salida, "info   datos del sistema y del procesador")?;
            writeln!(salida, "medir  RAM, CPU y tiempo de este proceso")?;
            writeln!(salida, "salir  termina")
        }
        Orden::Info => info(salida),
        Orden::Medir => medir(inicio, salida),
        Orden::Salir => Ok(()),
        Orden::Desconocida => writeln!(salida, "Todavía no sé hacer eso. Probá con «ayuda»."),
    }
}

fn info(salida: &mut impl Write) -> io::Result<()> {
    writeln!(salida, "Versión: {}", env!("CARGO_PKG_VERSION"))?;
    writeln!(salida, "Sistema: {}", std::env::consts::OS)?;
    writeln!(salida, "Arquitectura: {}", std::env::consts::ARCH)?;
    if let Ok(n) = std::thread::available_parallelism() {
        writeln!(salida, "Hilos disponibles: {n}")?;
    }
    #[cfg(target_arch = "x86_64")]
    {
        let si_no = |hay: bool| if hay { "sí" } else { "no" };
        writeln!(
            salida,
            "SSE4.2: {}",
            si_no(std::arch::is_x86_feature_detected!("sse4.2"))
        )?;
        writeln!(
            salida,
            "AVX: {}",
            si_no(std::arch::is_x86_feature_detected!("avx"))
        )?;
        writeln!(
            salida,
            "AVX2: {}",
            si_no(std::arch::is_x86_feature_detected!("avx2"))
        )?;
    }
    Ok(())
}

fn medir(inicio: Instant, salida: &mut impl Write) -> io::Result<()> {
    match plataforma::ram_pico_kib() {
        Some(kib) => writeln!(salida, "RAM pico: {:.1} MiB", kib as f64 / 1024.0)?,
        None => writeln!(salida, "RAM pico: no disponible")?,
    }
    match plataforma::tiempo_cpu() {
        Some(t) => writeln!(salida, "CPU usada: {:.1} ms", t.as_secs_f64() * 1000.0)?,
        None => writeln!(salida, "CPU usada: no disponible")?,
    }
    writeln!(
        salida,
        "Tiempo abierto: {:.1} s",
        inicio.elapsed().as_secs_f64()
    )
}
