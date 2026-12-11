use std::fs;
use std::time::Duration;

/// Máximo de memoria residente que llegó a usar el proceso.
pub fn ram_pico_kib() -> Option<u64> {
    let estado = fs::read_to_string("/proc/self/status").ok()?;
    let linea = estado.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    linea.split_whitespace().next()?.parse().ok()
}

/// Tiempo de CPU del hilo principal (el programa usa uno solo).
pub fn tiempo_cpu() -> Option<Duration> {
    let datos = fs::read_to_string("/proc/self/schedstat").ok()?;
    let nanos = datos.split_whitespace().next()?.parse().ok()?;
    Some(Duration::from_nanos(nanos))
}
