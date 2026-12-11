//! Todo lo que cambia entre Linux y Windows vive acá.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{ram_pico_kib, tiempo_cpu};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{ram_pico_kib, tiempo_cpu};

#[cfg(test)]
mod pruebas {
    #[test]
    fn mide_ram_y_cpu() {
        assert!(super::ram_pico_kib().expect("sin dato de RAM") > 0);
        assert!(super::tiempo_cpu().is_some());
    }
}
