//! Declaraciones a mano de las funciones de Windows, para no usar crates.

use std::env;
use std::ffi::{c_void, OsString};
use std::fs;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Duration;

use crate::apps::App;
use crate::orden::Carpeta;

use super::Fecha;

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

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[link(name = "shell32")]
extern "system" {
    fn SHGetKnownFolderPath(
        id: *const Guid,
        opciones: u32,
        token: *mut c_void,
        ruta: *mut *mut u16,
    ) -> i32;
    fn ShellExecuteW(
        ventana: *mut c_void,
        operacion: *const u16,
        archivo: *const u16,
        parametros: *const u16,
        carpeta: *const u16,
        mostrar: i32,
    ) -> isize;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reservado: *mut c_void, modo: u32) -> i32;
    fn CoTaskMemFree(puntero: *mut c_void);
}

/// Pregunta a Windows, así funciona aunque la carpeta esté en OneDrive.
pub fn carpeta(cual: Carpeta) -> Option<PathBuf> {
    #[rustfmt::skip]
    let id = match cual {
        Carpeta::Personal => Guid(0x5E6C858F, 0x0E22, 0x4760, [0x9A, 0xFE, 0xEA, 0x33, 0x17, 0xB6, 0x71, 0x73]),
        Carpeta::Escritorio => Guid(0xB4BFCC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41]),
        Carpeta::Descargas => Guid(0x374DE290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B]),
        Carpeta::Documentos => Guid(0xFDD39AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7]),
        Carpeta::Imagenes => Guid(0x33E28130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB]),
        Carpeta::Musica => Guid(0x4BD8D571, 0x6D19, 0x48D3, [0xBE, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0E, 0x43]),
        Carpeta::Videos => Guid(0x18989B1D, 0x99B5, 0x455B, [0x84, 0x1C, 0xAB, 0x7C, 0x74, 0xE4, 0xDD, 0xFC]),
    };
    let mut puntero: *mut u16 = ptr::null_mut();
    // SAFETY: Windows entrega una cadena terminada en cero, que se copia y se
    // libera con CoTaskMemFree (también si la llamada falla).
    unsafe {
        let estado = SHGetKnownFolderPath(&id, 0, ptr::null_mut(), &mut puntero);
        let ruta = (estado == 0 && !puntero.is_null()).then(|| {
            let mut largo = 0;
            while *puntero.add(largo) != 0 {
                largo += 1;
            }
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(
                puntero, largo,
            )))
        });
        CoTaskMemFree(puntero.cast());
        ruta
    }
}

/// Carpetas donde suelen estar los programas.
pub fn carpetas_programas() -> Vec<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|v| env::var_os(v).map(PathBuf::from))
        .chain(env::var_os("LOCALAPPDATA").map(|r| PathBuf::from(r).join("Programs")))
        .filter(|r| r.is_dir())
        .collect()
}

pub fn carpeta_datos() -> Option<PathBuf> {
    env::var_os("APPDATA").map(|r| PathBuf::from(r).join("velin-pal"))
}

/// Herramientas de Windows que no siempre tienen acceso directo.
const INCLUIDAS: &[(&str, &str)] = &[
    ("Paint", "mspaint.exe"),
    ("Panel de control", "control.exe"),
    ("Administrador de dispositivos", "devmgmt.msc"),
    ("PowerShell", r"WindowsPowerShell\v1.0\powershell.exe"),
    ("Bloc de notas", "notepad.exe"),
    ("Calculadora", "calc.exe"),
    ("Administrador de tareas", "taskmgr.exe"),
];

/// Las herramientas incluidas más los accesos directos del menú Inicio y del
/// Escritorio.
pub fn aplicaciones() -> Vec<App> {
    let mut apps = Vec::new();
    if let Some(raiz) = env::var_os("SystemRoot") {
        let sistema = PathBuf::from(raiz).join("System32");
        for (nombre, archivo) in INCLUIDAS {
            let ruta = sistema.join(archivo);
            if ruta.is_file() {
                apps.push(app(nombre.to_string(), ruta));
            }
        }
    }
    for variable in ["APPDATA", "ProgramData"] {
        if let Some(base) = env::var_os(variable) {
            let menu = PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs");
            accesos(&menu, 4, &mut apps);
        }
    }
    // Lo anclado a la barra de tareas.
    if let Some(base) = env::var_os("APPDATA") {
        let barra = PathBuf::from(base).join(r"Microsoft\Internet Explorer\Quick Launch");
        accesos(&barra, 3, &mut apps);
    }
    if let Some(escritorio) = carpeta(Carpeta::Escritorio) {
        accesos(&escritorio, 0, &mut apps);
    }
    if let Some(publico) = env::var_os("PUBLIC") {
        accesos(&PathBuf::from(publico).join("Desktop"), 0, &mut apps);
    }
    apps
}

fn app(nombre: String, ruta: PathBuf) -> App {
    App {
        nombre,
        ruta,
        comando: Vec::new(),
    }
}

fn accesos(carpeta: &Path, niveles: u8, apps: &mut Vec<App>) {
    let Ok(entradas) = fs::read_dir(carpeta) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            if niveles > 0 {
                accesos(&ruta, niveles - 1, apps);
            }
        } else if ruta
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
        {
            if let Some(nombre) = ruta.file_stem() {
                apps.push(app(nombre.to_string_lossy().into_owned(), ruta.clone()));
            }
        }
    }
}

/// Abre una ruta como lo haría un doble clic. No interpreta comandos.
fn doble_clic(ruta: &Path) -> io::Result<()> {
    let archivo: Vec<u16> = ruta.as_os_str().encode_wide().chain([0]).collect();
    let operacion: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    // SAFETY: las dos cadenas terminan en cero y viven durante la llamada.
    let estado = unsafe {
        // Apartamento de un hilo y sin DDE, como recomienda la documentación.
        CoInitializeEx(ptr::null_mut(), 0x2 | 0x4);
        ShellExecuteW(
            ptr::null_mut(),
            operacion.as_ptr(),
            archivo.as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    };
    if estado > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Windows devolvió el código {estado}"
        )))
    }
}

pub fn abrir_aplicacion(app: &App) -> io::Result<()> {
    doble_clic(&app.ruta)
}

pub fn abrir_ruta(ruta: &Path) -> io::Result<()> {
    doble_clic(ruta)
}

/// Abre una dirección web en el navegador predeterminado. Quien llama ya validó la URL.
pub fn abrir_url(url: &str) -> io::Result<()> {
    doble_clic(Path::new(url))
}

#[link(name = "advapi32")]
extern "system" {
    /// `RtlGenRandom`: bytes aleatorios criptográficos del sistema.
    fn SystemFunction036(buffer: *mut u8, largo: u32) -> u8;
}

/// Llena `buf` con bytes aleatorios del sistema operativo.
pub fn aleatorio(buf: &mut [u8]) -> bool {
    let Ok(largo) = u32::try_from(buf.len()) else {
        return false;
    };
    // SAFETY: `buf` es válido para `largo` bytes escribibles.
    unsafe { SystemFunction036(buf.as_mut_ptr(), largo) != 0 }
}

#[repr(C)]
#[derive(Default)]
struct HoraLocal {
    anio: u16,
    mes: u16,
    dia_semana: u16,
    dia: u16,
    hora: u16,
    minuto: u16,
    segundo: u16,
    milisegundos: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(hora: *mut HoraLocal);
    fn MoveFileExW(desde: *const u16, hacia: *const u16, opciones: u32) -> i32;
}

pub fn ahora() -> Option<Fecha> {
    let mut t = HoraLocal::default();
    // SAFETY: `t` es una estructura válida que Windows completa.
    unsafe { GetLocalTime(&mut t) };
    Some(Fecha {
        anio: i32::from(t.anio),
        mes: u32::from(t.mes),
        dia: u32::from(t.dia),
        dia_semana: u32::from(t.dia_semana),
        hora: u32::from(t.hora),
        minuto: u32::from(t.minuto),
    })
}

/// Mueve sin reemplazar nunca un archivo que ya exista en el destino.
pub fn mover_sin_pisar(desde: &Path, hacia: &Path) -> io::Result<()> {
    let a: Vec<u16> = desde.as_os_str().encode_wide().chain([0]).collect();
    let b: Vec<u16> = hacia.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: las dos cadenas terminan en cero y viven durante la llamada. Con
    // opciones en 0, Windows falla si el destino existe (no reemplaza).
    let bien = unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) };
    if bien != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn GetOEMCP() -> u32;
    fn MultiByteToWideChar(
        pagina: u32,
        banderas: u32,
        origen: *const u8,
        largo: i32,
        destino: *mut u16,
        capacidad: i32,
    ) -> i32;
}

/// Texto que sacó un programa de consola: Windows lo escribe en la página de códigos
/// OEM (850 en Argentina), no en UTF-8.
pub fn decodificar_consola(bytes: &[u8]) -> String {
    if bytes.is_empty() || bytes.len() > 1_000_000 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let largo = bytes.len() as i32;
    // SAFETY: `bytes` es válido para `largo` bytes; `ancho` tiene capacidad para el resultado
    // que Windows dijo que necesita.
    unsafe {
        let pagina = GetOEMCP();
        let necesita = MultiByteToWideChar(pagina, 0, bytes.as_ptr(), largo, ptr::null_mut(), 0);
        if necesita <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut ancho = vec![0u16; necesita as usize];
        let n = MultiByteToWideChar(
            pagina,
            0,
            bytes.as_ptr(),
            largo,
            ancho.as_mut_ptr(),
            necesita,
        );
        if n <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        String::from_utf16_lossy(&ancho[..n as usize])
    }
}

#[link(name = "user32")]
extern "system" {
    fn RegisterHotKey(ventana: *mut c_void, id: i32, modificadores: u32, tecla: u32) -> i32;
    fn UnregisterHotKey(ventana: *mut c_void, id: i32) -> i32;
    fn GetMessageW(mensaje: *mut Mensaje, ventana: *mut c_void, min: u32, max: u32) -> i32;
    fn PostThreadMessageW(hilo: u32, mensaje: u32, w: usize, l: isize) -> i32;
    fn ShowWindow(ventana: *mut c_void, orden: i32) -> i32;
    fn SetForegroundWindow(ventana: *mut c_void) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetConsoleWindow() -> *mut c_void;
    fn GetCurrentThreadId() -> u32;
    fn GetLastError() -> u32;
}

#[repr(C)]
struct Mensaje {
    ventana: *mut c_void,
    tipo: u32,
    w: usize,
    l: isize,
    tiempo: u32,
    x: i32,
    y: i32,
    // Margen por si la estructura de Windows trae campos privados al final.
    _relleno: [u32; 4],
}

const WM_HOTKEY: u32 = 0x0312;
const WM_APP: u32 = 0x8000;
static HILO_EN_ESPERA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Marca para que solo un aviso propio (y no cualquier mensaje) saque de la espera.
const SENAL_AVISO: usize = 0x5645_4C49;

/// Oculta la ventana y espera sin gastar CPU (bloqueada en `GetMessageW`) hasta que se
/// toque Ctrl+Alt+V o salte un aviso. Después vuelve a mostrar la ventana.
pub fn segundo_plano() -> Result<(), String> {
    use std::sync::atomic::Ordering;
    // SAFETY: llamadas simples a la API de Windows con punteros válidos; el hilo que
    // registra el atajo es el mismo que lo espera y lo libera.
    unsafe {
        let ventana = GetConsoleWindow();
        if ventana.is_null() {
            return Err("No encuentro la ventana de la consola.".into());
        }
        // MOD_ALT | MOD_CONTROL | MOD_NOREPEAT, tecla V.
        if RegisterHotKey(ptr::null_mut(), 1, 0x1 | 0x2 | 0x4000, 0x56) == 0 {
            return Err("No pude registrar Ctrl+Alt+V (¿otro programa ya lo usa?).".into());
        }
        HILO_EN_ESPERA.store(GetCurrentThreadId(), Ordering::SeqCst);
        ShowWindow(ventana, 0);
        let mut m: Mensaje = std::mem::zeroed();
        let motivo: Result<(), String> = loop {
            let r = GetMessageW(&mut m, ptr::null_mut(), 0, 0);
            if r < 0 {
                break Err(format!("GetMessage falló (código {})", GetLastError()));
            }
            if r == 0 {
                break Err("Windows pidió cerrar el hilo (WM_QUIT)".into());
            }
            if m.tipo == WM_HOTKEY && m.w == 1 {
                break Ok(());
            }
            if m.tipo == WM_APP && m.w == SENAL_AVISO {
                break Ok(());
            }
        };
        HILO_EN_ESPERA.store(0, Ordering::SeqCst);
        UnregisterHotKey(ptr::null_mut(), 1);
        ShowWindow(ventana, 9);
        SetForegroundWindow(ventana);
        motivo
    }
}

/// Saca a Velin Pal del segundo plano (lo usan los avisos). No hace nada si no está ahí.
pub fn despertar() {
    use std::sync::atomic::Ordering;
    let hilo = HILO_EN_ESPERA.load(Ordering::SeqCst);
    if hilo != 0 {
        // SAFETY: solo manda un mensaje al hilo que espera.
        unsafe { PostThreadMessageW(hilo, WM_APP, SENAL_AVISO, 0) };
    }
}
