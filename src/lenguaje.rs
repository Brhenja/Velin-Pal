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
    escalas: Vec<f32>,
    desde: usize,
    filas: usize,
    cols: usize,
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
    datos: Vec<u8>,
    embed: Mat,
    capas: Vec<Capa>,
    norm_final: Vec<f32>,
    salida: Option<Mat>,
    tokens: Vec<Vec<u8>>,
    uniones: HashMap<(u32, u32), (u32, u32)>,
    byte_a_id: Vec<u32>,
    hilos: usize,
    /// Cuentas en enteros con SSSE3 (más rápido, un poco menos exacto).
    rapido: bool,
    /// Tokens que puede decir (texto en español/latino): la salida solo calcula esos.
    permitidos: Vec<u32>,
    filtrar: bool,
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
    fn matriz(&mut self, filas: usize, cols: usize) -> io::Result<Mat> {
        let escalas = self.vector(filas)?;
        let desde = self.i;
        self.tomar(filas * cols)?;
        Ok(Mat {
            escalas,
            desde,
            filas,
            cols,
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
        let datos = fs::read(ruta)?;
        let malo = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        let mut l = Lector { b: &datos, i: 0 };
        if l.tomar(4)? != b"VPL1" {
            return Err(malo("lenguaje.bin no tiene el formato esperado"));
        }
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
        if !cfg.hidden.is_multiple_of(8)
            || !cfg.inter.is_multiple_of(8)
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
        let embed = l.matriz(cfg.vocab, cfg.hidden)?;
        let mut capas = Vec::with_capacity(cfg.capas);
        for _ in 0..cfg.capas {
            capas.push(Capa {
                norm_atencion: l.vector(cfg.hidden)?,
                wq: l.matriz(qdim, cfg.hidden)?,
                bq: l.vector(qdim)?,
                wk: l.matriz(kvdim, cfg.hidden)?,
                bk: l.vector(kvdim)?,
                wv: l.matriz(kvdim, cfg.hidden)?,
                bv: l.vector(kvdim)?,
                wo: l.matriz(cfg.hidden, qdim)?,
                norm_ffn: l.vector(cfg.hidden)?,
                gate: l.matriz(cfg.inter, cfg.hidden)?,
                up: l.matriz(cfg.inter, cfg.hidden)?,
                down: l.matriz(cfg.hidden, cfg.inter)?,
            });
        }
        let norm_final = l.vector(cfg.hidden)?;
        let salida = if cfg.atado {
            None
        } else {
            Some(l.matriz(cfg.vocab, cfg.hidden)?)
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
            hilos,
            rapido: tiene_ssse3(),
            permitidos,
            filtrar: true,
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
        (self.rapido && x.len().is_multiple_of(32)).then(|| cuantizar_act(x))
    }

    pub fn nueva_sesion(&self) -> Sesion {
        Sesion {
            k: vec![Vec::new(); self.cfg.capas],
            v: vec![Vec::new(); self.cfg.capas],
            pos: 0,
        }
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

    fn matvec(&self, m: &Mat, x: &[f32], act: Option<&Act>, y: &mut [f32]) {
        let datos = &self.datos[m.desde..m.desde + m.filas * m.cols];
        let trabajo = |r0: usize, salida: &mut [f32]| {
            for (i, o) in salida.iter_mut().enumerate() {
                let r = r0 + i;
                *o = m.escalas[r] * self.dot_fila(&datos[r * m.cols..(r + 1) * m.cols], x, act);
            }
        };
        if self.hilos > 1 && m.filas >= 512 {
            let trozo = m.filas.div_ceil(self.hilos);
            let trabajo = &trabajo;
            std::thread::scope(|s| {
                for (k, parte) in y.chunks_mut(trozo).enumerate() {
                    s.spawn(move || trabajo(k * trozo, parte));
                }
            });
        } else {
            trabajo(0, y);
        }
    }

    /// Puntaje solo de los tokens permitidos; el resto queda en menos infinito.
    fn salida_filtrada(&self, m: &Mat, x: &[f32], act: Option<&Act>) -> Vec<f32> {
        let datos = &self.datos[m.desde..m.desde + m.filas * m.cols];
        let calcular = |ids: &[u32]| -> Vec<f32> {
            ids.iter()
                .map(|&r| {
                    let r = r as usize;
                    m.escalas[r] * self.dot_fila(&datos[r * m.cols..(r + 1) * m.cols], x, act)
                })
                .collect()
        };
        let mut y = vec![f32::NEG_INFINITY; m.filas];
        let trozo = self.permitidos.len().div_ceil(self.hilos.max(1)).max(1);
        let calcular = &calcular;
        let partes: Vec<Vec<f32>> = std::thread::scope(|s| {
            let hilos: Vec<_> = self
                .permitidos
                .chunks(trozo)
                .map(|ids| s.spawn(move || calcular(ids)))
                .collect();
            hilos
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        });
        for (ids, valores) in self.permitidos.chunks(trozo).zip(partes) {
            for (id, v) in ids.iter().zip(valores) {
                y[*id as usize] = v;
            }
        }
        y
    }

    fn mat_vec(&self, m: &Mat, x: &[f32], act: Option<&Act>, sesgo: Option<&[f32]>) -> Vec<f32> {
        let mut y = vec![0.0; m.filas];
        self.matvec(m, x, act, &mut y);
        if let Some(b) = sesgo {
            y.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        }
        y
    }

    /// Procesa un token. Con `con_logits` devuelve el puntaje de cada token posible.
    pub fn paso(&self, s: &mut Sesion, token: u32, con_logits: bool) -> Option<Vec<f32>> {
        let c = &self.cfg;
        let (hd, nh, nkv) = (c.largo_cabeza, c.cabezas, c.cabezas_kv);
        let kvdim = nkv * hd;
        let t = token as usize;
        if t >= c.vocab {
            return None;
        }
        let fila =
            &self.datos[self.embed.desde + t * c.hidden..self.embed.desde + (t + 1) * c.hidden];
        let mut x: Vec<f32> = fila
            .iter()
            .map(|b| f32::from(*b as i8) * self.embed.escalas[t])
            .collect();

        // Ángulos de rotación de esta posición.
        let mitad = hd / 2;
        let (cos, sin): (Vec<f32>, Vec<f32>) = (0..mitad)
            .map(|i| {
                let inv = c.rope_theta.powf(-(2.0 * i as f32) / hd as f32);
                let a = s.pos as f32 * inv;
                (a.cos(), a.sin())
            })
            .unzip();
        let girar = |v: &mut [f32]| {
            for cab in v.chunks_mut(hd) {
                for i in 0..mitad {
                    let (a, b) = (cab[i], cab[i + mitad]);
                    cab[i] = a * cos[i] - b * sin[i];
                    cab[i + mitad] = b * cos[i] + a * sin[i];
                }
            }
        };

        for (l, capa) in self.capas.iter().enumerate() {
            let h = rms_norm(&x, &capa.norm_atencion, c.eps);
            let ah = self.entrada(&h);
            let mut q = self.mat_vec(&capa.wq, &h, ah.as_ref(), Some(&capa.bq));
            let mut k = self.mat_vec(&capa.wk, &h, ah.as_ref(), Some(&capa.bk));
            let v = self.mat_vec(&capa.wv, &h, ah.as_ref(), Some(&capa.bv));
            girar(&mut q);
            girar(&mut k);
            s.k[l].extend_from_slice(&k);
            s.v[l].extend_from_slice(&v);
            let largo = s.pos + 1;
            let escala = 1.0 / (hd as f32).sqrt();
            let mut o = vec![0.0f32; nh * hd];
            let grupo = nh / nkv;
            for cab in 0..nh {
                let g = cab / grupo;
                let qh = &q[cab * hd..(cab + 1) * hd];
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
            let sal = self.mat_vec(&capa.wo, &o, self.entrada(&o).as_ref(), None);
            x.iter_mut().zip(&sal).for_each(|(a, b)| *a += b);

            let h = rms_norm(&x, &capa.norm_ffn, c.eps);
            let ah = self.entrada(&h);
            let gate = self.mat_vec(&capa.gate, &h, ah.as_ref(), None);
            let up = self.mat_vec(&capa.up, &h, ah.as_ref(), None);
            let mezcla: Vec<f32> = gate
                .iter()
                .zip(&up)
                .map(|(g, u)| g / (1.0 + (-g).exp()) * u)
                .collect();
            let bajada = self.mat_vec(&capa.down, &mezcla, self.entrada(&mezcla).as_ref(), None);
            x.iter_mut().zip(&bajada).for_each(|(a, b)| *a += b);
        }
        s.pos += 1;
        if !con_logits {
            return None;
        }
        let h = rms_norm(&x, &self.norm_final, c.eps);
        let m = self.salida.as_ref().unwrap_or(&self.embed);
        let ah = self.entrada(&h);
        if self.filtrar {
            Some(self.salida_filtrada(m, &h, ah.as_ref()))
        } else {
            Some(self.mat_vec(m, &h, ah.as_ref(), None))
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
        let mut entrada = Vec::new();
        if s.pos == 0 {
            entrada.push(c.id_inicio);
            entrada.extend(self.codificar(&format!("system\n{sistema}")));
            entrada.push(c.id_fin_turno);
            entrada.extend(self.codificar("\n"));
        }
        entrada.push(c.id_inicio);
        entrada.extend(self.codificar(&format!("user\n{usuario}")));
        entrada.push(c.id_fin_turno);
        entrada.extend(self.codificar("\n"));
        entrada.push(c.id_inicio);
        entrada.extend(self.codificar("assistant\n"));
        let tope = c.max_pos.min(2048);
        if s.pos + entrada.len() + 8 > tope {
            return Err(io::Error::other("la charla ya es demasiado larga"));
        }
        let mut logits = None;
        for (i, t) in entrada.iter().enumerate() {
            logits = self.paso(s, *t, i + 1 == entrada.len());
        }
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
