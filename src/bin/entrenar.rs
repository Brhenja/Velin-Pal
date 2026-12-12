//! Herramienta de desarrollo: entrena el modelo y escribe `src/modelo.bin`.
//! No forma parte de lo que se usa a diario.
//!
//!   python3 tools/corpus.py > corpus.txt
//!   cargo run --release --bin entrenar -- corpus.txt src/ejemplos.txt tools/prueba.txt src/modelo.bin

#[allow(dead_code)]
#[path = "../modelo.rs"]
mod modelo;

use modelo::{limpiar, rasgos, Modelo, CASILLEROS, CLASES, DIM, OCULTAS};
use std::fs;

struct Azar(u64);
impl Azar {
    fn siguiente(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unidad(&mut self) -> f32 {
        (self.siguiente() >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn leer(ruta: &str) -> Vec<(usize, String)> {
    fs::read_to_string(ruta)
        .unwrap_or_else(|e| panic!("{ruta}: {e}"))
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let (c, f) = l.split_once('|')?;
            let clase = CLASES.iter().position(|n| *n == c)?;
            Some((clase, limpiar(f)))
        })
        .collect()
}

fn precision(m: &Modelo, datos: &[(usize, String)]) -> (f32, Vec<String>) {
    let mut bien = 0;
    let mut fallas = Vec::new();
    for (c, f) in datos {
        let p = m.predecir(f);
        let (mejor, prob) = p
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, v)| (i, *v))
            .unwrap();
        if mejor == *c {
            bien += 1;
        } else {
            fallas.push(format!(
                "«{f}» era {} y dijo {} ({:.0} %)",
                CLASES[*c],
                CLASES[mejor],
                prob * 100.0
            ));
        }
    }
    (bien as f32 / datos.len() as f32, fallas)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 4 {
        eprintln!("uso: entrenar corpus.txt ejemplos.txt prueba.txt salida.bin");
        std::process::exit(2);
    }
    let epocas: usize = std::env::var("EPOCAS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    let lr_denso: f32 = std::env::var("LR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.05);
    let lr_emb: f32 = std::env::var("LRE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);

    let corpus = leer(&a[0]);
    let oro = leer(&a[1]);
    let prueba = leer(&a[2]);
    // Lo escrito a mano vale más que lo generado.
    let mut datos: Vec<(usize, Vec<usize>)> = corpus.iter().map(|(c, f)| (*c, rasgos(f))).collect();
    for (c, f) in &oro {
        for _ in 0..4 {
            datos.push((*c, rasgos(f)));
        }
    }
    println!(
        "{} ejemplos ({} generados, {} a mano), {} de prueba",
        datos.len(),
        corpus.len(),
        oro.len(),
        prueba.len()
    );

    let k = CLASES.len();
    let mut az = Azar(0x1234_5678_9abc_def1);
    let mut e: Vec<f32> = (0..CASILLEROS * DIM)
        .map(|_| (az.unidad() - 0.5) * 0.2)
        .collect();
    let amp1 = (6.0 / (DIM + OCULTAS) as f32).sqrt();
    let mut w1: Vec<f32> = (0..OCULTAS * DIM)
        .map(|_| (az.unidad() * 2.0 - 1.0) * amp1)
        .collect();
    let mut b1 = vec![0.0f32; OCULTAS];
    let amp2 = (6.0 / (OCULTAS + k) as f32).sqrt();
    let mut w2: Vec<f32> = (0..k * OCULTAS)
        .map(|_| (az.unidad() * 2.0 - 1.0) * amp2)
        .collect();
    let mut b2 = vec![0.0f32; k];

    let total_pasos = epocas * datos.len();
    let mut paso = 0usize;
    let mut orden: Vec<usize> = (0..datos.len()).collect();
    let suavizado = 0.05f32;

    for epoca in 0..epocas {
        for i in (1..orden.len()).rev() {
            let j = (az.siguiente() % (i as u64 + 1)) as usize;
            orden.swap(i, j);
        }
        let mut perdida = 0.0f64;
        for &idx in &orden {
            let (clase, ref todos) = datos[idx];
            let decaer = 1.0 - paso as f32 / total_pasos as f32;
            paso += 1;
            let (lr, lre) = (lr_denso * decaer.max(0.02), lr_emb * decaer.max(0.02));
            // Se ignoran al azar algunos rasgos: da robustez ante errores de tipeo.
            let usados: Vec<usize> = todos
                .iter()
                .copied()
                .filter(|_| az.unidad() > 0.12)
                .collect();
            let usados = if usados.is_empty() {
                todos.clone()
            } else {
                usados
            };
            let n = usados.len() as f32;

            let mut p = [0.0f32; DIM];
            for &c in &usados {
                for d in 0..DIM {
                    p[d] += e[c * DIM + d];
                }
            }
            p.iter_mut().for_each(|v| *v /= n);

            let mut h = [0.0f32; OCULTAS];
            for j in 0..OCULTAS {
                let s: f32 = (0..DIM).map(|d| w1[j * DIM + d] * p[d]).sum();
                h[j] = (b1[j] + s).tanh();
            }
            let mut z = vec![0.0f32; k];
            for c in 0..k {
                z[c] = b2[c]
                    + (0..OCULTAS)
                        .map(|j| w2[c * OCULTAS + j] * h[j])
                        .sum::<f32>();
            }
            let max = z.iter().copied().fold(f32::MIN, f32::max);
            let mut suma = 0.0;
            for v in z.iter_mut() {
                *v = (*v - max).exp();
                suma += *v;
            }
            z.iter_mut().for_each(|v| *v /= suma);
            perdida -= f64::from(z[clase].max(1e-9).ln());

            // dz = probabilidad - objetivo (con suavizado de etiquetas)
            let mut dz = z.clone();
            for (c, v) in dz.iter_mut().enumerate() {
                let objetivo = if c == clase {
                    1.0 - suavizado
                } else {
                    suavizado / (k - 1) as f32
                };
                *v -= objetivo;
            }
            let mut dh = [0.0f32; OCULTAS];
            for c in 0..k {
                for j in 0..OCULTAS {
                    dh[j] += w2[c * OCULTAS + j] * dz[c];
                }
            }
            let mut dp = [0.0f32; DIM];
            for j in 0..OCULTAS {
                let dpre = dh[j] * (1.0 - h[j] * h[j]);
                for d in 0..DIM {
                    dp[d] += w1[j * DIM + d] * dpre;
                    w1[j * DIM + d] -= lr * dpre * p[d];
                }
                b1[j] -= lr * dpre;
            }
            for c in 0..k {
                for j in 0..OCULTAS {
                    w2[c * OCULTAS + j] -= lr * dz[c] * h[j];
                }
                b2[c] -= lr * dz[c];
            }
            for &c in &usados {
                for d in 0..DIM {
                    e[c * DIM + d] -= lre * dp[d] / n;
                }
            }
        }
        println!(
            "época {}: pérdida {:.4}",
            epoca + 1,
            perdida / orden.len() as f64
        );
    }

    let bytes = exportar(&e, &w1, &b1, &w2, &b2);
    let m = Modelo::de_bytes(&bytes).expect("el archivo exportado no se puede leer");
    let (p_corpus, _) = precision(&m, &corpus[..corpus.len().min(3000)]);
    let (p_prueba, fallas) = precision(&m, &prueba);
    println!("acierto en corpus (muestra): {:.1} %", p_corpus * 100.0);
    println!(
        "acierto en frases a mano: {:.1} % ({} de {})",
        p_prueba * 100.0,
        prueba.len() - fallas.len(),
        prueba.len()
    );
    for f in fallas {
        println!("  falló: {f}");
    }
    fs::write(&a[3], &bytes).expect("no pude escribir el modelo");
    println!("escrito {} ({} bytes)", a[3], bytes.len());
}

fn exportar(e: &[f32], w1: &[f32], b1: &[f32], w2: &[f32], b2: &[f32]) -> Vec<u8> {
    let mut v = b"VPM1".to_vec();
    for n in [CLASES.len(), CASILLEROS, DIM, OCULTAS] {
        v.extend((n as u32).to_le_bytes());
    }
    let mut escalas = Vec::with_capacity(CASILLEROS);
    for fila in e.chunks(DIM) {
        let max = fila.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let esc = if max > 0.0 { max / 127.0 } else { 1.0 };
        escalas.push(esc);
        v.extend(
            fila.iter()
                .map(|x| ((x / esc).round().clamp(-127.0, 127.0) as i8) as u8),
        );
    }
    for lista in [&escalas[..], w1, b1, w2, b2] {
        for x in lista {
            v.extend(x.to_le_bytes());
        }
    }
    v
}
