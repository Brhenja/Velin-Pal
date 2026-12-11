//! Todo lo que cambia entre Linux y Windows vive acá.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// Fecha y hora locales.
#[derive(Debug, Clone, Copy)]
pub struct Fecha {
    pub anio: i32,
    /// 1 a 12.
    pub mes: u32,
    pub dia: u32,
    /// 0 es domingo.
    pub dia_semana: u32,
    pub hora: u32,
    pub minuto: u32,
}

#[cfg(test)]
mod pruebas {
    use crate::orden::Carpeta;

    #[test]
    fn mide_ram_y_cpu() {
        assert!(super::ram_pico_kib().expect("sin dato de RAM") > 0);
        assert!(super::tiempo_cpu().is_some());
    }

    #[test]
    fn conoce_la_hora() {
        let f = super::ahora().expect("sin reloj");
        assert!(f.hora < 24 && f.minuto < 60 && (1..=12).contains(&f.mes) && f.anio >= 2024);
    }

    #[test]
    fn conoce_la_carpeta_personal() {
        assert!(super::carpeta(Carpeta::Personal).is_some());
    }
}
