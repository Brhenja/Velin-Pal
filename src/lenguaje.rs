//! Motor propio para correr un modelo de lenguaje chico ya entrenado (formato
//! `lenguaje.bin`, ver `tools/lm_formato.py`): tokenizador, capas de
//! transformer (como Qwen2) y generación. Los pesos van en enteros de 8 bits
//! y las cuentas en `f32` común: no hace falta AVX ni nada especial.
//!
//! Solo produce texto: no ejecuta nada de lo que dice.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

/// Los bytes del archivo del modelo: mapeados en memoria (no se copian ni se
/// leen enteros de entrada) o, si no se puede mapear, leídos a un vector.
struct Datos {
    ptr: *const u8,
    len: usize,
    propio: Option<Vec<u8>>,
}

// Solo se lee, y el archivo no se toca mientras el programa corre.
unsafe impl Send for Datos {}
unsafe impl Sync for Datos {}

impl std::ops::Deref for Datos {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &self.propio {
            Some(v) => v,
            // Seguro: `ptr` y `len` vienen de un mapeo de solo lectura vivo hasta el `Drop`.
            None => unsafe { std::slice::from_raw_parts(self.ptr, self.len) },
        }
    }
}

impl Drop for Datos {
    fn drop(&mut self) {
        if self.propio.is_none() {
            // Seguro: se mapeó con `mapear` y no se soltó antes.
            unsafe { soltar(self.ptr, self.len) };
        }
    }
}

impl Datos {
    fn abrir(ruta: &Path) -> io::Result<Datos> {
        let f = fs::File::open(ruta)?;
        let len = usize::try_from(f.metadata()?.len())
            .map_err(|_| io::Error::other("archivo demasiado grande"))?;
        if len > 0 && std::env::var_os("VELIN_SIN_MMAP").is_none() {
            // Seguro: el archivo se abre solo para leer y `len` es su largo.
            if let Some(ptr) = unsafe { mapear(&f, len) } {
                return Ok(Datos {
                    ptr,
                    len,
                    propio: None,
                });
            }
        }
        let v = fs::read(ruta)?;
        Ok(Datos {
            ptr: std::ptr::null(),
            len: v.len(),
            propio: Some(v),
        })
    }
}

#[cfg(unix)]
unsafe fn mapear(f: &fs::File, len: usize) -> Option<*const u8> {
    use std::os::unix::io::AsRawFd;
    extern "C" {
        fn mmap(
            dir: *mut std::ffi::c_void,
            len: usize,
            prot: i32,
            flags: i32,
            fd: i32,
            desde: i64,
        ) -> *mut std::ffi::c_void;
    }
    // PROT_READ = 1, MAP_PRIVATE = 2
    let p = mmap(std::ptr::null_mut(), len, 1, 2, f.as_raw_fd(), 0);
    (p as isize != -1).then_some(p as *const u8)
}

#[cfg(unix)]
unsafe fn soltar(ptr: *const u8, len: usize) {
    extern "C" {
        fn munmap(dir: *mut std::ffi::c_void, len: usize) -> i32;
    }
    munmap(ptr as *mut std::ffi::c_void, len);
}

#[cfg(windows)]
unsafe fn mapear(f: &fs::File, _len: usize) -> Option<*const u8> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    extern "system" {
        fn CreateFileMappingW(
            archivo: *mut c_void,
            atributos: *mut c_void,
            proteccion: u32,
            alto: u32,
            bajo: u32,
            nombre: *const u16,
        ) -> *mut c_void;
        fn MapViewOfFile(
            mapeo: *mut c_void,
            acceso: u32,
            alto: u32,
            bajo: u32,
            bytes: usize,
        ) -> *mut c_void;
        fn CloseHandle(h: *mut c_void) -> i32;
    }
    // PAGE_READONLY = 2, FILE_MAP_READ = 4
    let m = CreateFileMappingW(
        f.as_raw_handle(),
        std::ptr::null_mut(),
        2,
        0,
        0,
        std::ptr::null(),
    );
    if m.is_null() {
        return None;
    }
    let p = MapViewOfFile(m, 4, 0, 0, 0);
    CloseHandle(m);
    (!p.is_null()).then_some(p as *const u8)
}

#[cfg(windows)]
unsafe fn soltar(ptr: *const u8, _len: usize) {
    extern "system" {
        fn UnmapViewOfFile(dir: *const std::ffi::c_void) -> i32;
    }
    UnmapViewOfFile(ptr as *const std::ffi::c_void);
}

#[cfg(not(any(unix, windows)))]
unsafe fn mapear(_f: &fs::File, _len: usize) -> Option<*const u8> {
    None
}

#[cfg(not(any(unix, windows)))]
unsafe fn soltar(_ptr: *const u8, _len: usize) {}

/// Un trabajo para los hilos: la función a correr y el número de hilo.
struct Tarea(*const (dyn Fn(usize) + Sync), usize);
// Seguro: `correr` espera a que terminen todos antes de soltar la función.
unsafe impl Send for Tarea {}

/// Hilos que se crean una vez y se reutilizan (crear hilos en cada cuenta
/// cuesta mucho, sobre todo en Windows).
struct Pool {
    envios: Vec<std::sync::mpsc::Sender<Tarea>>,
    listo: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Pool {
    /// `ayudantes` hilos más el que llama.
    fn nuevo(ayudantes: usize) -> Pool {
        let (hecho, listo) = std::sync::mpsc::channel();
        let mut envios = Vec::new();
        for _ in 0..ayudantes {
            let (tx, rx) = std::sync::mpsc::channel::<Tarea>();
            let hecho = hecho.clone();
            let lanzado = std::thread::Builder::new()
                .stack_size(256 * 1024)
                .spawn(move || {
                    while let Ok(Tarea(f, k)) = rx.recv() {
                        // Seguro: quien envió espera el aviso antes de soltar `f`.
                        unsafe { (*f)(k) };
                        if hecho.send(()).is_err() {
                            break;
                        }
                    }
                });
            if lanzado.is_ok() {
                envios.push(tx);
            }
        }
        Pool {
            envios,
            listo: std::sync::Mutex::new(listo),
        }
    }

    fn hilos(&self) -> usize {
        self.envios.len() + 1
    }

    /// Corre `f(k)` para k en 0..hilos(), en paralelo, y espera a todos.
    fn correr(&self, f: &(dyn Fn(usize) + Sync)) {
        // Seguro: no se devuelve hasta que todos avisaron que terminaron.
        let p: *const (dyn Fn(usize) + Sync) =
            unsafe { std::mem::transmute::<&(dyn Fn(usize) + Sync), _>(f) };
        let mut enviados = 0;
        for (k, tx) in self.envios.iter().enumerate() {
            if tx.send(Tarea(p, k + 1)).is_ok() {
                enviados += 1;
            } else {
                f(k + 1);
            }
        }
        f(0);
        if let Ok(rx) = self.listo.lock() {
            for _ in 0..enviados {
                let _ = rx.recv();
            }
        }
    }
}

/// Para escribir desde varios hilos en lugares distintos de un mismo vector.
#[derive(Clone, Copy)]
struct Escritor(*mut f32);
unsafe impl Send for Escritor {}
unsafe impl Sync for Escritor {}
impl Escritor {
    /// Seguro si ningún otro hilo escribe en el mismo `i` y `i` está dentro del vector.
    unsafe fn poner(&self, i: usize, v: f32) {
        *self.0.add(i) = v;
    }
}

struct Config {
    vocab: usize,
    hidden: usize,
    inter: usize,
    capas: usize,
    cabezas: usize,
    cabezas_kv: usize,
    largo_cabeza: usize,
    atado: bool,
    max_pos: usize,
    id_inicio: u32,
    id_fin_turno: u32,
    id_fin: u32,
    rope_theta: f32,
    eps: f32,
}

/// Matriz de enteros de 8 bits con una escala por fila.
struct Mat {
    /// 8 bits: una escala por fila. 4 bits: una escala por cada 32 valores de la fila.
    escalas: Vec<f32>,
    desde: usize,
    filas: usize,
    cols: usize,
    bits: u8,
}

impl Mat {
    /// Cuántos bytes ocupan los pesos.
    fn bytes(&self) -> usize {
        if self.bits == 4 {
            self.filas * self.cols / 2
        } else {
            self.filas * self.cols
        }
    }
}

struct Capa {
    norm_atencion: Vec<f32>,
    wq: Mat,
    bq: Vec<f32>,
    wk: Mat,
    bk: Vec<f32>,
    wv: Mat,
    bv: Vec<f32>,
    wo: Mat,
    norm_ffn: Vec<f32>,
    gate: Mat,
    up: Mat,
    down: Mat,
}

pub struct Lenguaje {
    cfg: Config,
    datos: Datos,
    embed: Mat,
    capas: Vec<Capa>,
    norm_final: Vec<f32>,
    salida: Option<Mat>,
    tokens: Vec<Vec<u8>>,
    uniones: HashMap<(u32, u32), (u32, u32)>,
    byte_a_id: Vec<u32>,
    pool: Pool,
    /// Carpeta donde guardar el estado ya calculado del texto fijo del comienzo.
    cache: Option<std::path::PathBuf>,
    /// Cuentas en enteros con SSSE3 (más rápido, un poco menos exacto).
    rapido: bool,
    /// Tokens que puede decir (texto en español/latino): la salida solo calcula esos.
    permitidos: Vec<u32>,
    filtrar: bool,
    /// Las capas están en 4 bits: la entrada siempre va cuantizada.
    q4: bool,
}

/// Lo que el modelo ya leyó de la charla (la memoria de atención).
pub struct Sesion {
    k: Vec<Vec<f32>>,
    v: Vec<Vec<f32>>,
    pub pos: usize,
}

struct Lector<'a> {
    b: &'a [u8],
    i: usize,
}

impl Lector<'_> {
    fn tomar(&mut self, n: usize) -> io::Result<&[u8]> {
        let r = self.b.get(self.i..self.i + n).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "lenguaje.bin está incompleto")
        })?;
        self.i += n;
        Ok(r)
    }
    fn u32(&mut self) -> io::Result<u32> {
        let b = self.tomar(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn vector(&mut self, n: usize) -> io::Result<Vec<f32>> {
        Ok(self
            .tomar(n * 4)?
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect())
    }
    fn matriz(&mut self, filas: usize, cols: usize, bits: u8) -> io::Result<Mat> {
        let escalas = self.vector(if bits == 4 { filas * cols / 32 } else { filas })?;
        let desde = self.i;
        self.tomar(if bits == 4 {
            filas * cols / 2
        } else {
            filas * cols
        })?;
        Ok(Mat {
            escalas,
            desde,
            filas,
            cols,
            bits,
        })
    }
}

fn dot(w: &[u8], x: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    for (wc, xc) in w.chunks_exact(8).zip(x.chunks_exact(8)) {
        for k in 0..8 {
            acc[k] += f32::from(wc[k] as i8) * xc[k];
        }
    }
    acc.iter().sum()
}

/// Un vector de entrada en enteros de 8 bits, con una escala por cada 32 valores.
struct Act {
    q: Vec<i8>,
    escalas: Vec<f32>,
}

fn cuantizar_act(x: &[f32]) -> Act {
    let mut q = Vec::with_capacity(x.len());
    let mut escalas = Vec::with_capacity(x.len() / 32);
    for bloque in x.chunks(32) {
        let max = bloque.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let e = if max > 0.0 { max / 127.0 } else { 1.0 };
        escalas.push(e);
        q.extend(
            bloque
                .iter()
                .map(|v| (v / e).round().clamp(-127.0, 127.0) as i8),
        );
    }
    Act { q, escalas }
}

/// Producto punto de una fila de pesos (8 bits) con la entrada cuantizada.
fn dot_q8_comun(w: &[u8], a: &Act) -> f32 {
    let mut total = 0.0f32;
    for (b, (wb, xb)) in w.chunks_exact(32).zip(a.q.chunks_exact(32)).enumerate() {
        let mut s: i32 = 0;
        for k in 0..32 {
            s += i32::from(wb[k] as i8) * i32::from(xb[k]);
        }
        total += s as f32 * a.escalas[b];
    }
    total
}

/// Lo mismo con instrucciones SSSE3 (16 multiplicaciones por instrucción).
/// La tiene todo procesador x86 desde 2006, incluido el Celeron N2808.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
unsafe fn dot_q8_ssse3(w: &[u8], a: &Act) -> f32 {
    use std::arch::x86_64::*;
    let unos = _mm_set1_epi16(1);
    let mut total = _mm_setzero_ps();
    for b in 0..a.escalas.len() {
        let mut acc = _mm_setzero_si128();
        for mitad in 0..2 {
            let desde = b * 32 + mitad * 16;
            let wv = _mm_loadu_si128(w.as_ptr().add(desde) as *const __m128i);
            let xv = _mm_loadu_si128(a.q.as_ptr().add(desde) as *const __m128i);
            // |w| sin signo por |x| con el signo de w: el producto no cambia.
            let p = _mm_maddubs_epi16(_mm_abs_epi8(wv), _mm_sign_epi8(xv, wv));
            acc = _mm_add_epi32(acc, _mm_madd_epi16(p, unos));
        }
        total = _mm_add_ps(
            total,
            _mm_mul_ps(_mm_cvtepi32_ps(acc), _mm_set1_ps(a.escalas[b])),
        );
    }
    let mut v = [0.0f32; 4];
    _mm_storeu_ps(v.as_mut_ptr(), total);
    v.iter().sum()
}

/// Pesos de 4 bits: por cada 32 valores van 16 bytes (el byte j guarda el valor j
/// abajo y el j+16 arriba, cada uno más 8) y una escala. Producto con la entrada.
fn dot_q4_comun(w: &[u8], escalas: &[f32], a: &Act) -> f32 {
    let mut total = 0.0f32;
    for (b, bloque) in w.chunks_exact(16).enumerate() {
        let x = &a.q[b * 32..b * 32 + 32];
        let mut s: i32 = 0;
        for j in 0..16 {
            s += (i32::from(bloque[j] & 15) - 8) * i32::from(x[j]);
            s += (i32::from(bloque[j] >> 4) - 8) * i32::from(x[j + 16]);
        }
        total += s as f32 * escalas[b] * a.escalas[b];
    }
    total
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
unsafe fn dot_q4_ssse3(w: &[u8], escalas: &[f32], a: &Act) -> f32 {
    use std::arch::x86_64::*;
    let unos16 = _mm_set1_epi16(1);
    let unos8 = _mm_set1_epi8(1);
    let mascara = _mm_set1_epi8(0x0F);
    let mut total = _mm_setzero_ps();
    for (b, &esc) in escalas.iter().enumerate() {
        let bytes = _mm_loadu_si128(w.as_ptr().add(b * 16) as *const __m128i);
        let bajo = _mm_and_si128(bytes, mascara);
        let alto = _mm_and_si128(_mm_srli_epi16(bytes, 4), mascara);
        let xb = _mm_loadu_si128(a.q.as_ptr().add(b * 32) as *const __m128i);
        let xa = _mm_loadu_si128(a.q.as_ptr().add(b * 32 + 16) as *const __m128i);
        // Los pesos van de 0 a 15 (valor + 8): se multiplica y se resta 8 × suma(x).
        let p = _mm_add_epi16(_mm_maddubs_epi16(bajo, xb), _mm_maddubs_epi16(alto, xa));
        let sx = _mm_add_epi16(_mm_maddubs_epi16(unos8, xb), _mm_maddubs_epi16(unos8, xa));
        let d = _mm_sub_epi16(p, _mm_slli_epi16(sx, 3));
        let acc = _mm_madd_epi16(d, unos16);
        total = _mm_add_ps(
            total,
            _mm_mul_ps(_mm_cvtepi32_ps(acc), _mm_set1_ps(esc * a.escalas[b])),
        );
    }
    let mut v = [0.0f32; 4];
    _mm_storeu_ps(v.as_mut_ptr(), total);
    v.iter().sum()
}

fn rms_norm(x: &[f32], peso: &[f32], eps: f32) -> Vec<f32> {
    let media = x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
    let k = 1.0 / (media + eps).sqrt();
    x.iter().zip(peso).map(|(v, p)| v * k * p).collect()
}

fn tiene_ssse3() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("ssse3")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

impl Lenguaje {
    pub fn abrir(ruta: &Path) -> io::Result<Lenguaje> {
        let datos = Datos::abrir(ruta)?;
        let malo = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        let mut l = Lector { b: &datos, i: 0 };
        // VPL2: las matrices de las capas van en 4 bits (la de palabras, en 8).
        let bits_capas: u8 = match l.tomar(4)? {
            b"VPL1" => 8,
            b"VPL2" => 4,
            _ => return Err(malo("lenguaje.bin no tiene el formato esperado")),
        };
        let mut h = [0usize; 14];
        for x in h.iter_mut() {
            *x = l.u32()? as usize;
        }
        let rope_theta = l.f32()?;
        let eps = l.f32()?;
        let cfg = Config {
            vocab: h[0],
            hidden: h[1],
            inter: h[2],
            capas: h[3],
            cabezas: h[4],
            cabezas_kv: h[5],
            largo_cabeza: h[6],
            atado: h[7] == 1,
            max_pos: h[8],
            id_inicio: h[11] as u32,
            id_fin_turno: h[12] as u32,
            id_fin: h[13] as u32,
            rope_theta,
            eps,
        };
        let paso = if bits_capas == 4 { 32 } else { 8 };
        if !cfg.hidden.is_multiple_of(paso)
            || !cfg.inter.is_multiple_of(paso)
            || !(cfg.cabezas * cfg.largo_cabeza).is_multiple_of(paso)
            || cfg.cabezas_kv == 0
            || !cfg.cabezas.is_multiple_of(cfg.cabezas_kv)
        {
            return Err(malo("configuración del modelo no soportada"));
        }
        let (n_tokens, n_uniones) = (h[9], h[10]);
        let mut tokens = Vec::with_capacity(n_tokens);
        for _ in 0..n_tokens {
            let b = l.tomar(2)?;
            let n = usize::from(u16::from_le_bytes([b[0], b[1]]));
            tokens.push(l.tomar(n)?.to_vec());
        }
        let mut uniones = HashMap::with_capacity(n_uniones);
        for rango in 0..n_uniones {
            let (a, b, r) = (l.u32()?, l.u32()?, l.u32()?);
            uniones.insert((a, b), (rango as u32, r));
        }
        let mut byte_a_id = Vec::with_capacity(256);
        for _ in 0..256 {
            byte_a_id.push(l.u32()?);
        }

        let qdim = cfg.cabezas * cfg.largo_cabeza;
        let kvdim = cfg.cabezas_kv * cfg.largo_cabeza;
        let embed = l.matriz(cfg.vocab, cfg.hidden, 8)?;
        let mut capas = Vec::with_capacity(cfg.capas);
        for _ in 0..cfg.capas {
            capas.push(Capa {
                norm_atencion: l.vector(cfg.hidden)?,
                wq: l.matriz(qdim, cfg.hidden, bits_capas)?,
                bq: l.vector(qdim)?,
                wk: l.matriz(kvdim, cfg.hidden, bits_capas)?,
                bk: l.vector(kvdim)?,
                wv: l.matriz(kvdim, cfg.hidden, bits_capas)?,
                bv: l.vector(kvdim)?,
                wo: l.matriz(cfg.hidden, qdim, bits_capas)?,
                norm_ffn: l.vector(cfg.hidden)?,
                gate: l.matriz(cfg.inter, cfg.hidden, bits_capas)?,
                up: l.matriz(cfg.inter, cfg.hidden, bits_capas)?,
                down: l.matriz(cfg.hidden, cfg.inter, bits_capas)?,
            });
        }
        let norm_final = l.vector(cfg.hidden)?;
        let salida = if cfg.atado {
            None
        } else {
            Some(l.matriz(cfg.vocab, cfg.hidden, 8)?)
        };
        if l.i != datos.len() {
            return Err(malo("lenguaje.bin tiene datos de más"));
        }
        let permitidos: Vec<u32> = (0..tokens.len() as u32)
            .filter(|&i| {
                i == cfg.id_fin_turno
                    || i == cfg.id_fin
                    || std::str::from_utf8(&tokens[i as usize]).is_ok_and(|t| {
                        !t.is_empty()
                            && t.chars().all(|c| {
                                let n = c as u32;
                                n <= 0x24F || (0x2010..=0x2027).contains(&n) || n == 0x20AC
                            })
                    })
            })
            .collect();
        let hilos = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(4);
        let pool = Pool::nuevo(hilos - 1);
        Ok(Lenguaje {
            cfg,
            datos,
            embed,
            capas,
            norm_final,
            salida,
            tokens,
            uniones,
            byte_a_id,
            pool,
            cache: None,
            rapido: tiene_ssse3(),
            permitidos,
            filtrar: true,
            q4: bits_capas == 4,
        })
    }

    /// `true` fuerza las cuentas en `f32` (más lentas, sin pérdida): para verificar.
    pub fn exacto(&mut self, si: bool) {
        self.rapido = !si && tiene_ssse3();
    }

    /// `true` calcula el puntaje de todos los tokens (para verificar contra la referencia).
    pub fn completo(&mut self, si: bool) {
        self.filtrar = !si;
    }

    fn entrada(&self, x: &[f32]) -> Option<Act> {
        ((self.rapido || self.q4) && x.len().is_multiple_of(32)).then(|| cuantizar_act(x))
    }

    pub fn nueva_sesion(&self) -> Sesion {
        Sesion {
            k: vec![Vec::new(); self.cfg.capas],
            v: vec![Vec::new(); self.cfg.capas],
            pos: 0,
        }
    }

    /// Los bytes de pesos de una matriz.
    fn pesos(&self, m: &Mat) -> &[u8] {
        &self.datos[m.desde..m.desde + m.bytes()]
    }

    /// El resultado de la fila `r` de la matriz por la entrada.
    fn fila(&self, m: &Mat, datos: &[u8], r: usize, x: &[f32], act: Option<&Act>) -> f32 {
        if m.bits == 4 {
            let Some(a) = act else { return 0.0 };
            let nb = m.cols / 32;
            let (w, e) = (
                &datos[r * m.cols / 2..(r + 1) * m.cols / 2],
                &m.escalas[r * nb..(r + 1) * nb],
            );
            return match () {
                #[cfg(target_arch = "x86_64")]
                // Seguro: `rapido` solo es verdadero si `tiene_ssse3()` dio verdadero.
                () if self.rapido => unsafe { dot_q4_ssse3(w, e, a) },
                _ => dot_q4_comun(w, e, a),
            };
        }
        m.escalas[r] * self.dot_fila(&datos[r * m.cols..(r + 1) * m.cols], x, act)
    }

    fn dot_fila(&self, fila: &[u8], x: &[f32], act: Option<&Act>) -> f32 {
        match act {
            #[cfg(target_arch = "x86_64")]
            // Seguro: solo hay `act` rápido si `tiene_ssse3()` dio verdadero.
            Some(a) if self.rapido => unsafe { dot_q8_ssse3(fila, a) },
            Some(a) => dot_q8_comun(fila, a),
            None => dot(fila, x),
        }
    }

    /// Reparte `0..n` entre los hilos: cada uno recibe un tramo `(desde, hasta)`.
    fn paralelo(&self, n: usize, f: &(dyn Fn(usize, usize) + Sync)) {
        let h = self.pool.hilos();
        let trozo = n.div_ceil(h).max(1);
        self.pool.correr(&|k| {
            let (d, e) = (k * trozo, ((k + 1) * trozo).min(n));
            if d < e {
                f(d, e);
            }
        });
    }

    /// Multiplica la matriz por varios vectores a la vez: cada fila de pesos se lee
    /// una sola vez y se usa para todos (el cuello es leer la memoria, no sumar).
    /// Devuelve `xs.len()` vectores de `m.filas` valores, uno tras otro.
    fn matmul(
        &self,
        m: &Mat,
        xs: &[Vec<f32>],
        acts: &[Option<Act>],
        sesgo: Option<&[f32]>,
    ) -> Vec<f32> {
        let datos = self.pesos(m);
        let mut y = vec![0.0f32; xs.len() * m.filas];
        let w = Escritor(y.as_mut_ptr());
        let trabajo = |d: usize, e: usize| {
            for r in d..e {
                for (b, x) in xs.iter().enumerate() {
                    let mut v = self.fila(m, datos, r, x, acts[b].as_ref());
                    if let Some(s) = sesgo {
                        v += s[r];
                    }
                    // Seguro: cada fila `r` la hace un solo hilo.
                    unsafe { w.poner(b * m.filas + r, v) };
                }
            }
        };
        if m.filas >= 512 {
            self.paralelo(m.filas, &trabajo);
        } else {
            trabajo(0, m.filas);
        }
        y
    }

    /// Puntaje solo de los tokens permitidos; el resto queda en menos infinito.
    fn salida_filtrada(&self, m: &Mat, x: &[f32], act: Option<&Act>) -> Vec<f32> {
        let datos = self.pesos(m);
        let mut y = vec![f32::NEG_INFINITY; m.filas];
        let w = Escritor(y.as_mut_ptr());
        self.paralelo(self.permitidos.len(), &|d, e| {
            for &id in &self.permitidos[d..e] {
                let r = id as usize;
                let v = self.fila(m, datos, r, x, act);
                // Seguro: los `id` son distintos y cada tramo lo hace un solo hilo.
                unsafe { w.poner(r, v) };
            }
        });
        y
    }

    fn mat_vec(&self, m: &Mat, x: &[f32], act: Option<&Act>) -> Vec<f32> {
        let a = [act.map(|a| Act {
            q: a.q.clone(),
            escalas: a.escalas.clone(),
        })];
        self.matmul(m, std::slice::from_ref(&x.to_vec()), &a, None)
    }

    /// Procesa un token. Con `con_logits` devuelve el puntaje de cada token posible.
    pub fn paso(&self, s: &mut Sesion, token: u32, con_logits: bool) -> Option<Vec<f32>> {
        self.paso_lote(s, &[token], con_logits)
    }

    /// Procesa varios tokens seguidos (el texto de entrada) juntos: lee los pesos
    /// una vez por tanda en vez de una por token. Con `con_logits` devuelve el
    /// puntaje de lo que sigue al último.
    pub fn paso_lote(&self, s: &mut Sesion, tokens: &[u32], con_logits: bool) -> Option<Vec<f32>> {
        const TANDA: usize = 32;
        let mut ultimo = None;
        let n = tokens.len();
        for (i, tanda) in tokens.chunks(TANDA).enumerate() {
            let es_ultima = (i + 1) * TANDA >= n;
            ultimo = self.tanda(s, tanda, con_logits && es_ultima);
            if self.cfg.vocab == 0 || (ultimo.is_none() && con_logits && es_ultima) {
                return None;
            }
        }
        ultimo
    }

    fn tanda(&self, s: &mut Sesion, tokens: &[u32], con_logits: bool) -> Option<Vec<f32>> {
        let c = &self.cfg;
        let (hd, nh, nkv) = (c.largo_cabeza, c.cabezas, c.cabezas_kv);
        let kvdim = nkv * hd;
        let qdim = nh * hd;
        let nb = tokens.len();
        let pos0 = s.pos;
        let mut xs: Vec<Vec<f32>> = Vec::with_capacity(nb);
        for &token in tokens {
            let t = token as usize;
            if t >= c.vocab {
                return None;
            }
            let fila =
                &self.datos[self.embed.desde + t * c.hidden..self.embed.desde + (t + 1) * c.hidden];
            xs.push(
                fila.iter()
                    .map(|b| f32::from(*b as i8) * self.embed.escalas[t])
                    .collect(),
            );
        }

        // Ángulos de rotación de cada posición.
        let mitad = hd / 2;
        let angulos: Vec<(Vec<f32>, Vec<f32>)> = (0..nb)
            .map(|b| {
                (0..mitad)
                    .map(|i| {
                        let inv = c.rope_theta.powf(-(2.0 * i as f32) / hd as f32);
                        let a = (pos0 + b) as f32 * inv;
                        (a.cos(), a.sin())
                    })
                    .unzip()
            })
            .collect();
        let girar = |v: &mut [f32], b: usize| {
            let (cos, sin) = &angulos[b];
            for cab in v.chunks_mut(hd) {
                for i in 0..mitad {
                    let (a, bb) = (cab[i], cab[i + mitad]);
                    cab[i] = a * cos[i] - bb * sin[i];
                    cab[i + mitad] = bb * cos[i] + a * sin[i];
                }
            }
        };
        let trozos = |y: &[f32], filas: usize| -> Vec<Vec<f32>> {
            y.chunks(filas).map(<[f32]>::to_vec).collect()
        };
        let entradas =
            |hs: &[Vec<f32>]| -> Vec<Option<Act>> { hs.iter().map(|h| self.entrada(h)).collect() };

        for (l, capa) in self.capas.iter().enumerate() {
            let hs: Vec<Vec<f32>> = xs
                .iter()
                .map(|x| rms_norm(x, &capa.norm_atencion, c.eps))
                .collect();
            let ah = entradas(&hs);
            let mut q = trozos(&self.matmul(&capa.wq, &hs, &ah, Some(&capa.bq)), qdim);
            let mut k = trozos(&self.matmul(&capa.wk, &hs, &ah, Some(&capa.bk)), kvdim);
            let v = self.matmul(&capa.wv, &hs, &ah, Some(&capa.bv));
            for b in 0..nb {
                girar(&mut q[b], b);
                girar(&mut k[b], b);
                s.k[l].extend_from_slice(&k[b]);
            }
            s.v[l].extend_from_slice(&v);
            let escala = 1.0 / (hd as f32).sqrt();
            let grupo = nh / nkv;
            let mut os: Vec<Vec<f32>> = Vec::with_capacity(nb);
            for (b, qb) in q.iter().enumerate() {
                let largo = pos0 + b + 1;
                let mut o = vec![0.0f32; qdim];
                for cab in 0..nh {
                    let g = cab / grupo;
                    let qh = &qb[cab * hd..(cab + 1) * hd];
                    let mut puntos: Vec<f32> = (0..largo)
                        .map(|p| {
                            let kp = &s.k[l][p * kvdim + g * hd..p * kvdim + (g + 1) * hd];
                            kp.iter().zip(qh).map(|(a, b)| a * b).sum::<f32>() * escala
                        })
                        .collect();
                    let max = puntos.iter().copied().fold(f32::MIN, f32::max);
                    let mut suma = 0.0;
                    for p in puntos.iter_mut() {
                        *p = (*p - max).exp();
                        suma += *p;
                    }
                    let oh = &mut o[cab * hd..(cab + 1) * hd];
                    for (p, peso) in puntos.iter().enumerate() {
                        let vp = &s.v[l][p * kvdim + g * hd..p * kvdim + (g + 1) * hd];
                        let w = peso / suma;
                        for (a, b) in oh.iter_mut().zip(vp) {
                            *a += w * b;
                        }
                    }
                }
                os.push(o);
            }
            let sal = self.matmul(&capa.wo, &os, &entradas(&os), None);
            for (x, d) in xs.iter_mut().zip(sal.chunks(c.hidden)) {
                x.iter_mut().zip(d).for_each(|(a, b)| *a += b);
            }

            let hs: Vec<Vec<f32>> = xs
                .iter()
                .map(|x| rms_norm(x, &capa.norm_ffn, c.eps))
                .collect();
            let ah = entradas(&hs);
            let gate = self.matmul(&capa.gate, &hs, &ah, None);
            let up = self.matmul(&capa.up, &hs, &ah, None);
            let mezcla: Vec<Vec<f32>> = gate
                .chunks(c.inter)
                .zip(up.chunks(c.inter))
                .map(|(g, u)| {
                    g.iter()
                        .zip(u)
                        .map(|(g, u)| g / (1.0 + (-g).exp()) * u)
                        .collect()
                })
                .collect();
            let bajada = self.matmul(&capa.down, &mezcla, &entradas(&mezcla), None);
            for (x, d) in xs.iter_mut().zip(bajada.chunks(c.hidden)) {
                x.iter_mut().zip(d).for_each(|(a, b)| *a += b);
            }
        }
        s.pos += nb;
        if !con_logits {
            return None;
        }
        let h = rms_norm(&xs[nb - 1], &self.norm_final, c.eps);
        let m = self.salida.as_ref().unwrap_or(&self.embed);
        let ah = self.entrada(&h);
        if self.filtrar {
            Some(self.salida_filtrada(m, &h, ah.as_ref()))
        } else {
            Some(self.mat_vec(m, &h, ah.as_ref()))
        }
    }

    // ---------------------------------------------------------------- tokenizador

    /// Cuántos caracteres (del arreglo) abarca el próximo pedazo, como lo
    /// parte el patrón de Qwen2.
    fn largo_pretoken(c: &[char]) -> usize {
        let n = c.len();
        let letra = |x: char| x.is_alphabetic();
        let num = |x: char| x.is_numeric();
        let salto = |x: char| x == '\r' || x == '\n';
        // Contracciones: 's 't 'm 'd 're 've 'll
        if c[0] == '\'' && n > 1 {
            let a = c[1].to_ascii_lowercase();
            if matches!(a, 's' | 't' | 'm' | 'd') {
                return 2;
            }
            if n > 2 {
                let b = c[2].to_ascii_lowercase();
                if matches!((a, b), ('r', 'e') | ('v', 'e') | ('l', 'l')) {
                    return 3;
                }
            }
        }
        // Letras, con un carácter que no sea letra, número ni salto delante.
        let ini = if !salto(c[0]) && !letra(c[0]) && !num(c[0]) && n > 1 && letra(c[1]) {
            1
        } else if letra(c[0]) {
            0
        } else {
            usize::MAX
        };
        if ini != usize::MAX {
            let mut j = ini;
            while j < n && letra(c[j]) {
                j += 1;
            }
            return j;
        }
        if num(c[0]) {
            return 1;
        }
        // Símbolos: espacio opcional, símbolos y saltos al final.
        let mut j = usize::from(c[0] == ' ');
        let k0 = j;
        while j < n && !c[j].is_whitespace() && !letra(c[j]) && !num(c[j]) {
            j += 1;
        }
        if j > k0 {
            while j < n && salto(c[j]) {
                j += 1;
            }
            return j;
        }
        // Espacios.
        let mut fin = 0;
        while fin < n && c[fin].is_whitespace() {
            fin += 1;
        }
        if let Some(ultimo) = c[..fin].iter().rposition(|x| salto(*x)) {
            return ultimo + 1;
        }
        if fin == n || fin == 1 {
            return fin;
        }
        fin - 1
    }

    pub fn codificar(&self, texto: &str) -> Vec<u32> {
        let chars: Vec<char> = texto.chars().collect();
        let mut ids = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let n = Self::largo_pretoken(&chars[i..]).max(1);
            let pedazo: String = chars[i..i + n].iter().collect();
            i += n;
            let mut partes: Vec<u32> = pedazo
                .bytes()
                .map(|b| self.byte_a_id[usize::from(b)])
                .collect();
            while partes.len() > 1 {
                let mejor = partes
                    .windows(2)
                    .enumerate()
                    .filter_map(|(p, w)| self.uniones.get(&(w[0], w[1])).map(|u| (u.0, p, u.1)))
                    .min();
                let Some((_, p, r)) = mejor else { break };
                partes[p] = r;
                partes.remove(p + 1);
            }
            ids.extend(partes);
        }
        ids
    }

    fn bytes_de(&self, id: u32) -> &[u8] {
        self.tokens.get(id as usize).map_or(&[], |t| t.as_slice())
    }

    /// Un texto largo que el tokenizador parte en muchos pedacitos (teclazos,
    /// letras sin sentido): el español normal da unos 0,3 tokens por carácter.
    pub fn parece_ruido(&self, texto: &str) -> bool {
        let n = texto.chars().filter(|c| !c.is_whitespace()).count();
        n >= 20 && self.codificar(texto).len() as f32 > 0.5 * n as f32
    }

    /// Carpeta para guardar el estado del texto fijo del comienzo.
    pub fn con_cache(&mut self, carpeta: std::path::PathBuf) {
        self.cache = Some(carpeta);
    }

    fn ruta_prefijo(&self) -> Option<std::path::PathBuf> {
        self.cache.as_ref().map(|c| c.join("prefijo.kv"))
    }

    /// Identifica el texto fijo y este modelo: si cambia cualquiera, no se reusa.
    fn clave_prefijo(&self, prefijo: &[u32]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mezclar = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        mezclar(self.datos.len() as u64);
        mezclar(u64::from(self.rapido));
        prefijo.iter().for_each(|&t| mezclar(u64::from(t)));
        h
    }

    fn cargar_prefijo(&self, s: &mut Sesion, prefijo: &[u32]) -> bool {
        let Some(ruta) = self.ruta_prefijo() else {
            return false;
        };
        let Ok(b) = fs::read(ruta) else { return false };
        let kvdim = self.cfg.cabezas_kv * self.cfg.largo_cabeza;
        let n = prefijo.len();
        let esperado = 4 + 8 + 4 + self.cfg.capas * 2 * n * kvdim * 4;
        if b.len() != esperado
            || &b[..4] != b"VPK1"
            || b[4..12] != self.clave_prefijo(prefijo).to_le_bytes()
            || b[12..16] != (n as u32).to_le_bytes()
        {
            return false;
        }
        let mut l = Lector { b: &b, i: 16 };
        let mut k = Vec::new();
        let mut v = Vec::new();
        for _ in 0..self.cfg.capas {
            match (l.vector(n * kvdim), l.vector(n * kvdim)) {
                (Ok(a), Ok(c)) => {
                    k.push(a);
                    v.push(c);
                }
                _ => return false,
            }
        }
        s.k = k;
        s.v = v;
        s.pos = n;
        true
    }

    fn guardar_prefijo(&self, s: &Sesion, prefijo: &[u32]) {
        let Some(ruta) = self.ruta_prefijo() else {
            return;
        };
        let mut b = Vec::new();
        b.extend_from_slice(b"VPK1");
        b.extend_from_slice(&self.clave_prefijo(prefijo).to_le_bytes());
        b.extend_from_slice(&(prefijo.len() as u32).to_le_bytes());
        for (k, v) in s.k.iter().zip(&s.v) {
            for x in k.iter().chain(v) {
                b.extend_from_slice(&x.to_le_bytes());
            }
        }
        // Es solo una caché: si no se puede guardar, no pasa nada.
        if let Some(dir) = ruta.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let tmp = ruta.with_extension("tmp");
        if fs::write(&tmp, b).is_ok() {
            let _ = fs::rename(&tmp, &ruta);
        }
    }

    // ---------------------------------------------------------------- charla

    /// Una sola pregunta, sin recordar nada antes ni después.
    pub fn responder(
        &self,
        sistema: &str,
        pregunta: &str,
        max_nuevos: usize,
        penalizacion: f32,
        salida: &mut dyn FnMut(&str),
    ) -> io::Result<String> {
        let mut s = self.nueva_sesion();
        self.turno(&mut s, sistema, pregunta, max_nuevos, penalizacion, salida)
    }

    /// Deja la sesión lista para contestar: el texto fijo del comienzo (de la caché
    /// si se puede) y el pedido. Devuelve los tokens del pedido, todavía sin procesar.
    fn preparar(&self, s: &mut Sesion, sistema: &str, usuario: &str) -> io::Result<Vec<u32>> {
        let c = &self.cfg;
        if s.pos == 0 {
            let mut prefijo = vec![c.id_inicio];
            prefijo.extend(self.codificar(&format!("system\n{sistema}")));
            prefijo.push(c.id_fin_turno);
            prefijo.extend(self.codificar("\n"));
            // El texto fijo del comienzo es siempre el mismo: si ya se calculó en
            // otra ocasión, se carga del disco en vez de procesarlo de nuevo.
            if !self.cargar_prefijo(s, &prefijo) {
                self.paso_lote(s, &prefijo, false);
                self.guardar_prefijo(s, &prefijo);
            }
        }
        let mut entrada = vec![c.id_inicio];
        entrada.extend(self.codificar(&format!("user\n{usuario}")));
        entrada.push(c.id_fin_turno);
        entrada.extend(self.codificar("\n"));
        entrada.push(c.id_inicio);
        entrada.extend(self.codificar("assistant\n"));
        if s.pos + entrada.len() + 8 > c.max_pos.min(2048) {
            return Err(io::Error::other("la charla ya es demasiado larga"));
        }
        Ok(entrada)
    }

    /// Elige entre opciones marcadas con una letra (A, B, C…) mirando una sola
    /// palabra de salida: no genera texto. Devuelve la probabilidad de cada opción
    /// (suman 1 entre ellas). Sirve para clasificar un pedido sin dejar que el
    /// modelo escriba nada.
    pub fn elegir(
        &self,
        s: &mut Sesion,
        sistema: &str,
        usuario: &str,
        letras: &[char],
    ) -> io::Result<Vec<f32>> {
        let entrada = self.preparar(s, sistema, usuario)?;
        let logits = self
            .paso_lote(s, &entrada, true)
            .ok_or_else(|| io::Error::other("el modelo no devolvió nada"))?;
        let puntos: Vec<f32> = letras
            .iter()
            .map(|l| {
                self.codificar(&l.to_string())
                    .first()
                    .and_then(|t| logits.get(*t as usize).copied())
                    .unwrap_or(f32::NEG_INFINITY)
            })
            .collect();
        let max = puntos.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let exp: Vec<f32> = puntos.iter().map(|p| (p - max).exp()).collect();
        let suma: f32 = exp.iter().sum();
        Ok(exp.iter().map(|e| e / suma).collect())
    }

    /// Un turno de una charla que sigue: lo anterior queda en la sesión y no se
    /// vuelve a procesar. `salida` recibe el texto a medida que sale.
    pub fn turno(
        &self,
        s: &mut Sesion,
        sistema: &str,
        usuario: &str,
        max_nuevos: usize,
        penalizacion: f32,
        salida: &mut dyn FnMut(&str),
    ) -> io::Result<String> {
        let c = &self.cfg;
        let entrada = self.preparar(s, sistema, usuario)?;
        let tope = c.max_pos.min(2048);
        let mut logits = self.paso_lote(s, &entrada, true);
        let mut texto = String::new();
        let mut pendiente: Vec<u8> = Vec::new();
        let mut dichos: Vec<u32> = Vec::new();
        for _ in 0..max_nuevos.min(tope - s.pos - 2) {
            let Some(mut l) = logits.take() else { break };
            // Penaliza lo recién dicho para que no se repita en bucle.
            if penalizacion != 1.0 {
                for t in dichos.iter().rev().take(64) {
                    let v = &mut l[*t as usize];
                    *v = if *v > 0.0 {
                        *v / penalizacion
                    } else {
                        *v * penalizacion
                    };
                }
            }
            let siguiente = l
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map_or(0, |m| m.0 as u32);
            if siguiente == c.id_fin_turno || siguiente == c.id_fin {
                break;
            }
            dichos.push(siguiente);
            pendiente.extend_from_slice(self.bytes_de(siguiente));
            let validos = match std::str::from_utf8(&pendiente) {
                Ok(_) => pendiente.len(),
                Err(e) => e.valid_up_to(),
            };
            if validos > 0 {
                let trozo = String::from_utf8_lossy(&pendiente[..validos]).into_owned();
                salida(&trozo);
                texto.push_str(&trozo);
                pendiente.drain(..validos);
            }
            logits = self.paso(s, siguiente, true);
        }
        // Se cierra el turno para que la próxima pregunta siga de acá.
        self.paso(s, c.id_fin_turno, false);
        for t in self.codificar("\n") {
            self.paso(s, t, false);
        }
        Ok(texto)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::path::PathBuf;

    fn mini() -> Lenguaje {
        let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/datos/lm_mini.bin");
        Lenguaje::abrir(&r).expect("falta tests/datos/lm_mini.bin")
    }

    fn esperado() -> Vec<(String, String, String)> {
        let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/datos/lm_mini.txt");
        std::fs::read_to_string(r)
            .unwrap()
            .lines()
            .map(|l| {
                let mut p = l.splitn(3, '|');
                (
                    p.next().unwrap().to_string(),
                    p.next().unwrap().to_string(),
                    p.next().unwrap_or("").to_string(),
                )
            })
            .collect()
    }

    fn de_hex(h: &str) -> String {
        let b: Vec<u8> = (0..h.len() / 2)
            .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        String::from_utf8(b).unwrap()
    }

    #[test]
    fn tokeniza_igual_que_la_referencia() {
        let m = mini();
        let mut n = 0;
        for (tipo, a, b) in esperado() {
            if tipo == "texto" {
                let ids: Vec<u32> = b.split(',').map(|x| x.parse().unwrap()).collect();
                assert_eq!(m.codificar(&de_hex(&a)), ids, "texto {:?}", de_hex(&a));
                n += 1;
            }
        }
        assert_eq!(n, 3);
    }

    #[test]
    fn el_camino_rapido_es_parecido() {
        let mut m = mini();
        m.completo(true);
        let datos = esperado();
        let campo = |nombre: &str| {
            datos
                .iter()
                .find(|d| d.0 == nombre)
                .map(|d| d.1.clone())
                .unwrap()
        };
        let ids: Vec<u32> = campo("ids")
            .split(',')
            .map(|x| x.parse().unwrap())
            .collect();
        let logits: Vec<f32> = campo("logits")
            .split(',')
            .map(|x| x.parse().unwrap())
            .collect();
        let correr = |m: &Lenguaje| {
            let mut s = m.nueva_sesion();
            let mut u = Vec::new();
            for t in &ids {
                u = m.paso(&mut s, *t, true).unwrap();
            }
            u
        };
        m.exacto(false);
        let rapido = correr(&m);
        m.exacto(true);
        let exacto = correr(&m);
        let rango = logits.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        for ((r, e), l) in rapido.iter().zip(&exacto).zip(&logits) {
            assert!((e - l).abs() < 1e-3);
            assert!((r - e).abs() < 0.05 * rango, "{r} vs {e}");
        }
    }

    #[test]
    fn el_producto_con_ssse3_da_lo_mismo_que_el_comun() {
        let mut estado = 12345u32;
        let mut azar = || {
            estado = estado.wrapping_mul(1664525).wrapping_add(1013904223);
            (estado >> 24) as u8
        };
        let x: Vec<f32> = (0..128).map(|_| f32::from(azar()) / 40.0 - 3.0).collect();
        let a = cuantizar_act(&x);
        let w: Vec<u8> = (0..128)
            .map(|_| (azar() % 255) as i32 as u8)
            .map(|b| if b == 128 { 0 } else { b })
            .collect();
        let comun = dot_q8_comun(&w, &a);
        if tiene_ssse3() {
            #[cfg(target_arch = "x86_64")]
            {
                let simd = unsafe { dot_q8_ssse3(&w, &a) };
                assert!(
                    (simd - comun).abs() <= comun.abs() * 1e-5 + 1e-3,
                    "{simd} vs {comun}"
                );
            }
        }
    }

    #[test]
    fn las_cuentas_coinciden_con_la_referencia() {
        let mut m = mini();
        m.exacto(true);
        m.completo(true);
        let datos = esperado();
        let campo = |nombre: &str| {
            datos
                .iter()
                .find(|d| d.0 == nombre)
                .map(|d| d.1.clone())
                .unwrap()
        };
        let ids: Vec<u32> = campo("ids")
            .split(',')
            .map(|x| x.parse().unwrap())
            .collect();
        let argmax: Vec<usize> = campo("argmax")
            .split(',')
            .map(|x| x.parse().unwrap())
            .collect();
        let logits: Vec<f32> = campo("logits")
            .split(',')
            .map(|x| x.parse().unwrap())
            .collect();

        let mut s = m.nueva_sesion();
        let mut ultimo = Vec::new();
        for (i, t) in ids.iter().enumerate() {
            let l = m.paso(&mut s, *t, true).unwrap();
            let mejor = l
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap()
                .0;
            assert_eq!(mejor, argmax[i], "paso {i}");
            ultimo = l;
        }
        assert_eq!(ultimo.len(), logits.len());
        for (a, b) in ultimo.iter().zip(&logits) {
            assert!((a - b).abs() < 1e-3, "{a} vs {b}");
        }
    }

    #[test]
    fn genera_y_se_corta_solo() {
        let m = mini();
        let mut trozos = 0;
        let t = m
            .responder("sos un asistente", "hola", 5, 1.1, &mut |_| trozos += 1)
            .unwrap();
        // Con pesos al azar el texto no tiene sentido, pero no debe romperse.
        assert!(trozos <= 5 && t.chars().count() <= 20, "{t:?}");
        assert!(m
            .responder("x", &"a".repeat(5000), 5, 1.1, &mut |_| {})
            .is_err());
    }

    #[test]
    fn la_charla_sigue_entre_turnos() {
        let m = mini();
        let mut s = m.nueva_sesion();
        m.turno(&mut s, "x", "hola", 3, 1.1, &mut |_| {}).unwrap();
        let tras_uno = s.pos;
        assert!(tras_uno > 8);
        m.turno(&mut s, "x", "chau", 3, 1.1, &mut |_| {}).unwrap();
        // El segundo turno no repite el sistema: suma menos que el primero.
        assert!(s.pos - tras_uno < tras_uno + 3);
        assert!(s.pos > tras_uno);
    }

    #[test]
    fn el_lote_da_lo_mismo_que_token_por_token() {
        let mut m = mini();
        m.completo(true);
        let ids: Vec<u32> = (0..70).map(|i| (i * 7 + 3) % 200).collect();
        let (mut a, mut b) = (m.nueva_sesion(), m.nueva_sesion());
        let mut ultimo = None;
        for (i, t) in ids.iter().enumerate() {
            ultimo = m.paso(&mut a, *t, i + 1 == ids.len());
        }
        let lote = m.paso_lote(&mut b, &ids, true);
        let (x, y) = (ultimo.unwrap(), lote.unwrap());
        assert_eq!(a.pos, b.pos);
        for (p, q) in x.iter().zip(&y) {
            assert!((p - q).abs() < 1e-3, "{p} vs {q}");
        }
    }

    #[test]
    fn la_cache_del_prefijo_da_lo_mismo() {
        let dir = std::env::temp_dir().join(format!("velin-kv-{}", std::process::id()));
        let mut m = mini();
        m.con_cache(dir.clone());
        let sin = m
            .responder("sos un asistente", "hola", 4, 1.1, &mut |_| {})
            .unwrap();
        assert!(dir.join("prefijo.kv").exists());
        // La segunda vez el comienzo sale del disco y la respuesta no cambia.
        let con = m
            .responder("sos un asistente", "hola", 4, 1.1, &mut |_| {})
            .unwrap();
        assert_eq!(sin, con);
        // Con otro texto fijo no se reusa (se recalcula y se pisa).
        m.responder("otro texto", "hola", 2, 1.1, &mut |_| {})
            .unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    /// Cuantiza una fila a 4 bits igual que `tools/lm_formato.py`.
    fn cuantizar_q4(fila: &[f32]) -> (Vec<f32>, Vec<u8>) {
        let (mut escalas, mut bytes) = (Vec::new(), Vec::new());
        for b in fila.chunks(32) {
            let max = b.iter().fold(0.0f32, |a, x| a.max(x.abs()));
            let e = if max > 0.0 { max / 7.0 } else { 1.0 };
            let q: Vec<i32> = b
                .iter()
                .map(|x| ((x / e).round() as i32).clamp(-8, 7))
                .collect();
            escalas.push(e);
            for j in 0..16 {
                bytes.push(((q[j] + 8) as u8) | (((q[j + 16] + 8) as u8) << 4));
            }
        }
        (escalas, bytes)
    }

    #[test]
    fn el_producto_de_4_bits_da_lo_esperado() {
        let mut z = 12345u32;
        let mut azar = || {
            z = z.wrapping_mul(1664525).wrapping_add(1013904223);
            (z >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        let w: Vec<f32> = (0..256).map(|_| azar()).collect();
        let x: Vec<f32> = (0..256).map(|_| azar() * 3.0).collect();
        let (e, bytes) = cuantizar_q4(&w);
        let a = cuantizar_act(&x);
        // Referencia: los pesos ya cuantizados, multiplicados en decimal.
        let mut referencia = 0.0f32;
        for (b, blq) in bytes.chunks_exact(16).enumerate() {
            for j in 0..16 {
                referencia += (f32::from(blq[j] & 15) - 8.0) * e[b] * x[b * 32 + j];
                referencia += (f32::from(blq[j] >> 4) - 8.0) * e[b] * x[b * 32 + j + 16];
            }
        }
        let comun = dot_q4_comun(&bytes, &e, &a);
        assert!(
            (comun - referencia).abs() < 0.05 * referencia.abs().max(1.0),
            "{comun} vs {referencia}"
        );
        #[cfg(target_arch = "x86_64")]
        if tiene_ssse3() {
            // Seguro: se comprobó que el procesador tiene SSSE3.
            let rapido = unsafe { dot_q4_ssse3(&bytes, &e, &a) };
            assert!((rapido - comun).abs() < 1e-3, "{rapido} vs {comun}");
        }
        // Y la cuantización no se aleja mucho de los pesos originales.
        let exacto: f32 = w.iter().zip(&x).map(|(a, b)| a * b).sum();
        assert!(
            (comun - exacto).abs() < 0.35 * exacto.abs().max(1.0),
            "{comun} vs {exacto}"
        );
    }

    #[test]
    fn el_modelo_de_4_bits_se_parece_al_de_8() {
        let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/datos/lm_mini_q4.bin");
        let mut q4 = Lenguaje::abrir(&r).expect("falta tests/datos/lm_mini_q4.bin");
        let mut q8 = mini();
        q4.completo(true);
        q8.completo(true);
        assert!(q4.q4 && !q8.q4);
        let ids: Vec<u32> = (0..20).map(|i| (i * 11 + 5) % 200).collect();
        let (mut a, mut b) = (q4.nueva_sesion(), q8.nueva_sesion());
        let x = q4.paso_lote(&mut a, &ids, true).unwrap();
        let y = q8.paso_lote(&mut b, &ids, true).unwrap();
        let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
        for (p, q) in x.iter().zip(&y) {
            ab += f64::from(*p) * f64::from(*q);
            aa += f64::from(*p) * f64::from(*p);
            bb += f64::from(*q) * f64::from(*q);
        }
        let coseno = ab / (aa.sqrt() * bb.sqrt());
        assert!(coseno > 0.9, "coseno {coseno}");
        // Y genera sin romperse.
        let t = q4.responder("x", "hola", 4, 1.1, &mut |_| {}).unwrap();
        assert!(t.chars().count() <= 20);
    }

    #[test]
    fn partidor_de_pedazos() {
        let p = |s: &str| {
            let c: Vec<char> = s.chars().collect();
            let mut v = Vec::new();
            let mut i = 0;
            while i < c.len() {
                let n = Lenguaje::largo_pretoken(&c[i..]);
                v.push(c[i..i + n].iter().collect::<String>());
                i += n;
            }
            v
        };
        assert_eq!(p("hola mundo"), ["hola", " mundo"]);
        assert_eq!(p("it's 42!"), ["it", "'s", " ", "4", "2", "!"]);
        assert_eq!(p("a  b"), ["a", " ", " b"]);
        assert_eq!(p("x\n\ny"), ["x", "\n\n", "y"]);
    }
}
