//! El modelo propio: vectores de palabras y de pedacitos de palabras (como
//! fastText) que se promedian, una capa oculta y una salida con una
//! probabilidad por intención.
//!
//! Se entrena afuera (`src/bin/entrenar.rs`, con un corpus que genera
//! `tools/corpus.py`) y acá solo se lee y se usa. Los vectores se guardan
//! como enteros de 8 bits para que el archivo sea chico. No usa AVX ni
//! ninguna instrucción especial: son cuentas comunes con `f32`.

/// Intenciones, en el orden en que las devuelve el modelo.
pub const CLASES: [&str; 31] = [
    "abrir",
    "buscar",
    "ordenar",
    "deshacer",
    "saludo",
    "estado",
    "gracias",
    "despedida",
    "identidad",
    "capacidades",
    "chiste",
    "queja",
    "internet",
    "hora",
    "fecha",
    "calculo",
    "animo",
    "saber",
    "nada",
    "ir",
    "listar",
    "pesar",
    "carpeta_nueva",
    "archivo_nuevo",
    "sistema",
    "donde",
    "proyecto",
    "nota",
    "temporizador",
    "clave",
    "web",
];

/// Cantidad de casilleros donde se reparten palabras y pedacitos.
pub const CASILLEROS: usize = 32768;
/// Largo de cada vector.
pub const DIM: usize = 40;
/// Neuronas de la capa oculta.
pub const OCULTAS: usize = 64;

const MAGIA: &[u8; 4] = b"VPM1";

fn hash(prefijo: u8, texto: &str) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ u64::from(prefijo);
    for b in texto.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    ((h ^ (h >> 29)) % CASILLEROS as u64) as usize
}

/// Casilleros que enciende una frase ya limpia (minúsculas, sin acentos,
/// palabras separadas por un espacio): cada palabra, sus pedacitos de 3 a 5
/// letras y cada par de palabras seguidas.
pub fn rasgos(frase: &str) -> Vec<usize> {
    let mut v = Vec::new();
    let mut anterior = "<s>";
    for palabra in frase.split(' ').filter(|p| !p.is_empty()).take(40) {
        v.push(hash(b'w', palabra));
        let letras: Vec<char> = std::iter::once('<')
            .chain(palabra.chars().take(30))
            .chain(std::iter::once('>'))
            .collect();
        for largo in 3..=5 {
            for ventana in letras.windows(largo) {
                let s: String = ventana.iter().collect();
                v.push(hash(b'n', &s));
            }
        }
        v.push(hash(b'b', &format!("{anterior} {palabra}")));
        anterior = palabra;
    }
    v.push(hash(b'b', &format!("{anterior} </s>")));
    v
}

pub struct Modelo {
    vectores: Vec<i8>,
    escalas: Vec<f32>,
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    b2: Vec<f32>,
}

fn leer_f32(bytes: &[u8], desde: &mut usize, n: usize) -> Option<Vec<f32>> {
    let trozo = bytes.get(*desde..*desde + n * 4)?;
    *desde += n * 4;
    Some(
        trozo
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
    )
}

impl Modelo {
    pub fn de_bytes(bytes: &[u8]) -> Option<Modelo> {
        let cabecera = bytes.get(..20)?;
        if &cabecera[..4] != MAGIA {
            return None;
        }
        let campo = |i: usize| {
            u32::from_le_bytes([
                cabecera[4 + i * 4],
                cabecera[5 + i * 4],
                cabecera[6 + i * 4],
                cabecera[7 + i * 4],
            ]) as usize
        };
        if (campo(0), campo(1), campo(2), campo(3)) != (CLASES.len(), CASILLEROS, DIM, OCULTAS) {
            return None;
        }
        let mut i = 20;
        let vectores: Vec<i8> = bytes
            .get(i..i + CASILLEROS * DIM)?
            .iter()
            .map(|b| *b as i8)
            .collect();
        i += CASILLEROS * DIM;
        let escalas = leer_f32(bytes, &mut i, CASILLEROS)?;
        let w1 = leer_f32(bytes, &mut i, OCULTAS * DIM)?;
        let b1 = leer_f32(bytes, &mut i, OCULTAS)?;
        let w2 = leer_f32(bytes, &mut i, CLASES.len() * OCULTAS)?;
        let b2 = leer_f32(bytes, &mut i, CLASES.len())?;
        (i == bytes.len()).then_some(Modelo {
            vectores,
            escalas,
            w1,
            b1,
            w2,
            b2,
        })
    }

    /// El promedio de los vectores de lo que enciende la frase.
    pub fn resumen(&self, frase: &str) -> [f32; DIM] {
        let r = rasgos(frase);
        let mut p = [0.0f32; DIM];
        for &c in &r {
            let fila = &self.vectores[c * DIM..(c + 1) * DIM];
            let e = self.escalas[c];
            for (a, b) in p.iter_mut().zip(fila) {
                *a += f32::from(*b) * e;
            }
        }
        let n = r.len().max(1) as f32;
        p.iter_mut().for_each(|a| *a /= n);
        p
    }

    /// Probabilidad de cada intención (suman 1).
    pub fn predecir(&self, frase: &str) -> Vec<f32> {
        self.salida(&self.resumen(frase))
    }

    fn salida(&self, p: &[f32; DIM]) -> Vec<f32> {
        let h: Vec<f32> = (0..OCULTAS)
            .map(|j| {
                let fila = &self.w1[j * DIM..(j + 1) * DIM];
                (self.b1[j] + fila.iter().zip(p).map(|(a, b)| a * b).sum::<f32>()).tanh()
            })
            .collect();
        let mut z: Vec<f32> = (0..CLASES.len())
            .map(|k| {
                let fila = &self.w2[k * OCULTAS..(k + 1) * OCULTAS];
                self.b2[k] + fila.iter().zip(&h).map(|(a, b)| a * b).sum::<f32>()
            })
            .collect();
        let max = z.iter().copied().fold(f32::MIN, f32::max);
        let mut suma = 0.0;
        for v in z.iter_mut() {
            *v = (*v - max).exp();
            suma += *v;
        }
        z.iter_mut().for_each(|v| *v /= suma);
        z
    }
}

/// Parecido entre dos resúmenes, de -1 a 1.
pub fn coseno(a: &[f32; DIM], b: &[f32; DIM]) -> f32 {
    let punto: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        punto / (na * nb)
    }
}

/// Minúsculas, sin acentos ni signos, con las palabras separadas por un espacio.
pub fn limpiar(frase: &str) -> String {
    let normal: String = frase
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            otro => otro,
        })
        .collect();
    normal
        .split(|c: char| c.is_whitespace() || "¿?¡!,;:\"'«»|()".contains(c))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
