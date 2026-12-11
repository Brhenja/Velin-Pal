//! Todo lo que cambia entre Linux y Windows vive acá.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(test)]
mod pruebas {
    use crate::orden::Carpeta;

    #[test]
    fn mide_ram_y_cpu() {
        assert!(super::ram_pico_kib().expect("sin dato de RAM") > 0);
        assert!(super::tiempo_cpu().is_some());
    }

    #[test]
    fn conoce_la_carpeta_personal() {
        assert!(super::carpeta(Carpeta::Personal).is_some());
    }
}
