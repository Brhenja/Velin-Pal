//! Red neuronal propia: una capa oculta, entrada de trozos de palabras.
//!
//! texto → trozos de palabras → 1024 casilleros → 32 neuronas → intención

pub const ENTRADAS: usize = 1024;
const OCULTAS: usize = 32;

/// Vector disperso: (casillero, valor).
pub type Rasgos = Vec<(usize, f32)>;

/// Convierte un texto ya normalizado en rasgos. Los trozos de letras hacen que
/// «abrime», «abrir» y «abrilo» se parezcan, y que un error de tipeo pese poco.
pub fn rasgos(texto: &str) -> Rasgos {
    let mut cuenta = vec![0.0f32; ENTRADAS];
    for palabra in texto.split_whitespace() {
        let letras: Vec<char> = format!("<{palabra}>").chars().collect();
        for n in 2..=4 {
            for trozo in letras.windows(n) {
                cuenta[casillero(trozo.iter().copied())] += 1.0;
            }
        }
        // La palabra entera pesa más que un trozo.
        cuenta[casillero(letras.iter().copied())] += 2.0;
    }
    let norma = cuenta.iter().map(|v| v * v).sum::<f32>().sqrt();
    cuenta
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0.0)
        .map(|(i, v)| (i, v / norma))
        .collect()
}

/// FNV-1a.
fn casillero(letras: impl Iterator<Item = char>) -> usize {
    let mut h: u32 = 2_166_136_261;
    for c in letras {
        h = (h ^ u32::from(c)).wrapping_mul(16_777_619);
    }
    h as usize % ENTRADAS
}

/// Generador xorshift: con semilla fija, el entrenamiento es repetible.
struct Azar(u64);

impl Azar {
    fn siguiente(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Entre -0.5 y 0.5.
    fn peso(&mut self) -> f32 {
        (self.siguiente() >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    }
}

pub struct Red {
    salidas: usize,
    /// ENTRADAS × OCULTAS
    a: Vec<f32>,
    sesgo_a: [f32; OCULTAS],
    /// OCULTAS × salidas
    b: Vec<f32>,
    sesgo_b: Vec<f32>,
}

impl Red {
    pub fn entrenar(ejemplos: &[(Rasgos, usize)], salidas: usize) -> Red {
        let mut azar = Azar(0x5EED_1234_ABCD_0001);
        let mut red = Red {
            salidas,
            a: (0..ENTRADAS * OCULTAS).map(|_| azar.peso() * 0.2).collect(),
            sesgo_a: [0.0; OCULTAS],
            b: (0..OCULTAS * salidas).map(|_| azar.peso() * 0.4).collect(),
            sesgo_b: vec![0.0; salidas],
        };
        let mut orden: Vec<usize> = (0..ejemplos.len()).collect();
        for epoca in 0..60 {
            // Fisher-Yates.
            for i in (1..orden.len()).rev() {
                orden.swap(i, (azar.siguiente() % (i as u64 + 1)) as usize);
            }
            let paso = 0.5 / (1.0 + epoca as f32 / 20.0);
            for &i in &orden {
                let (x, clase) = &ejemplos[i];
                red.aprender(x, *clase, paso);
            }
        }
        red
    }

    fn adelante(&self, x: &Rasgos) -> ([f32; OCULTAS], Vec<f32>) {
        let mut h = self.sesgo_a;
        for &(i, v) in x {
            for (hj, w) in h.iter_mut().zip(&self.a[i * OCULTAS..(i + 1) * OCULTAS]) {
                *hj += v * w;
            }
        }
        h.iter_mut().for_each(|v| *v = v.tanh());

        let mut y = self.sesgo_b.clone();
        for (j, hj) in h.iter().enumerate() {
            for (yk, w) in y.iter_mut().zip(&self.b[j * self.salidas..]) {
                *yk += hj * w;
            }
        }
        // Softmax.
        let mayor = y.iter().copied().fold(f32::MIN, f32::max);
        y.iter_mut().for_each(|v| *v = (*v - mayor).exp());
        let suma: f32 = y.iter().sum();
        y.iter_mut().for_each(|v| *v /= suma);
        (h, y)
    }

    /// Un paso de descenso por gradiente (retropropagación).
    fn aprender(&mut self, x: &Rasgos, clase: usize, paso: f32) {
        let (h, mut error) = self.adelante(x);
        error[clase] -= 1.0;

        let mut error_h = [0.0f32; OCULTAS];
        for j in 0..OCULTAS {
            let fila = &mut self.b[j * self.salidas..(j + 1) * self.salidas];
            for (w, e) in fila.iter_mut().zip(&error) {
                error_h[j] += *w * e;
                *w -= paso * e * h[j];
            }
            error_h[j] *= 1.0 - h[j] * h[j];
        }
        for (s, e) in self.sesgo_b.iter_mut().zip(&error) {
            *s -= paso * e;
        }
        for &(i, v) in x {
            for (w, e) in self.a[i * OCULTAS..(i + 1) * OCULTAS]
                .iter_mut()
                .zip(&error_h)
            {
                *w -= paso * e * v;
            }
        }
        for (s, e) in self.sesgo_a.iter_mut().zip(&error_h) {
            *s -= paso * e;
        }
    }

    /// Para guardar lo entrenado y no repetir el entrenamiento en cada uso.
    pub fn a_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(4 + 4 * self.a.len());
        v.extend((self.salidas as u32).to_le_bytes());
        for f in self
            .a
            .iter()
            .chain(&self.sesgo_a)
            .chain(&self.b)
            .chain(&self.sesgo_b)
        {
            v.extend(f.to_le_bytes());
        }
        v
    }

    pub fn de_bytes(bytes: &[u8], salidas: usize) -> Option<Red> {
        let esperado = 4 + 4 * (ENTRADAS * OCULTAS + OCULTAS + OCULTAS * salidas + salidas);
        if bytes.len() != esperado
            || u32::from_le_bytes(bytes[..4].try_into().ok()?) as usize != salidas
        {
            return None;
        }
        let mut f = bytes[4..]
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        let a: Vec<f32> = f.by_ref().take(ENTRADAS * OCULTAS).collect();
        let mut sesgo_a = [0.0; OCULTAS];
        for s in &mut sesgo_a {
            *s = f.next()?;
        }
        let b: Vec<f32> = f.by_ref().take(OCULTAS * salidas).collect();
        let sesgo_b: Vec<f32> = f.collect();
        let sanos = a
            .iter()
            .chain(&sesgo_a)
            .chain(&b)
            .chain(&sesgo_b)
            .all(|v| v.is_finite());
        sanos.then_some(Red {
            salidas,
            a,
            sesgo_a,
            b,
            sesgo_b,
        })
    }

    /// Probabilidad de cada clase.
    pub fn predecir(&self, x: &Rasgos) -> Vec<f32> {
        self.adelante(x).1
    }
}
