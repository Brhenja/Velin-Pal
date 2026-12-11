//! Declaraciones a mano de las funciones de Windows, para no usar crates.

use std::ffi::c_void;
use std::mem::size_of;
use std::time::Duration;

#[repr(C)]
#[derive(Default)]
struct ContadoresMemoria {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

#[repr(C)]
#[derive(Default)]
struct FileTime {
    bajo: u32,
    alto: u32,
}

impl FileTime {
    /// Unidades de 100 nanosegundos.
    fn unidades(&self) -> u64 {
        (u64::from(self.alto) << 32) | u64::from(self.bajo)
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn K32GetProcessMemoryInfo(
        proceso: *mut c_void,
        contadores: *mut ContadoresMemoria,
        tamanio: u32,
    ) -> i32;
    fn GetProcessTimes(
        proceso: *mut c_void,
        creacion: *mut FileTime,
        salida: *mut FileTime,
        nucleo: *mut FileTime,
        usuario: *mut FileTime,
    ) -> i32;
}

/// Máximo de memoria física (working set) que llegó a usar el proceso.
pub fn ram_pico_kib() -> Option<u64> {
    let mut c = ContadoresMemoria::default();
    let tamanio = size_of::<ContadoresMemoria>() as u32;
    c.cb = tamanio;
    // SAFETY: `c` es una estructura válida del tamaño informado, y el
    // pseudo-handle del proceso actual no hace falta cerrarlo.
    let bien = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, tamanio) };
    (bien != 0).then(|| c.peak_working_set_size as u64 / 1024)
}

pub fn tiempo_cpu() -> Option<Duration> {
    let mut creacion = FileTime::default();
    let mut salida = FileTime::default();
    let mut nucleo = FileTime::default();
    let mut usuario = FileTime::default();
    // SAFETY: los cuatro punteros apuntan a estructuras válidas y distintas.
    let bien = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creacion,
            &mut salida,
            &mut nucleo,
            &mut usuario,
        )
    };
    (bien != 0).then(|| Duration::from_nanos((nucleo.unidades() + usuario.unidades()) * 100))
}
