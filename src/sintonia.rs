//! Herramienta de desarrollo: ajusta con una búsqueda evolutiva los números que
//! ordenan los resultados de Wikipedia. Uso:
//!   velin-pal sintonizar <wikipedia.bin> <pruebas.txt>
//! `pruebas.txt` tiene una pregunta por línea: `pregunta|título esperado`.
//! Las líneas pares entrenan y las impares validan (así se nota si se memoriza).

use crate::orden::normalizar;
use crate::wikipedia::{self, Wikipedia, N_PESOS, PESOS_BASE};
use std::path::Path;

struct Azar(u64);
impl Azar {
    fn siguiente(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Aproximadamente normal, de media 0 y desvío 1.
    fn normal(&mut self) -> f32 {
        (0..6).map(|_| self.siguiente()).sum::<f32>() - 3.0
    }
}

const LIMITES: [(f32, f32); N_PESOS] = [
    (0.0, 6.0),
    (10.0, 300.0),
    (0.0, 30.0),
    (0.5, 4.0),
    (0.0, 10.0),
    (1.0, 12.0),
    (1.0, 2.0),
    (0.3, 1.0),
    (1.0, 4.0),
];

fn puntos(w: &mut Wikipedia, pesos: [f32; N_PESOS], casos: &[(String, String)]) -> f32 {
    w.con_pesos(pesos);
    let mut total = 0.0;
    for (pregunta, esperado) in casos {
        let persona = normalizar(pregunta).starts_with("quien");
        let Ok(r) = w.buscar(&wikipedia::tema(pregunta), 3, persona) else {
            continue;
        };
        match r
            .iter()
            .position(|a| normalizar(&a.titulo) == normalizar(esperado))
        {
            Some(0) => total += 1.0,
            Some(_) => total += 0.2,
            None => {}
        }
    }
    total / casos.len().max(1) as f32
}

pub fn correr(a: &[String]) -> Option<std::process::ExitCode> {
    if a.first().map(String::as_str) != Some("sintonizar") || a.len() < 3 {
        return None;
    }
    let Ok(mut w) = Wikipedia::abrir(Path::new(&a[1])) else {
        eprintln!("no pude abrir {}", a[1]);
        return Some(std::process::ExitCode::FAILURE);
    };
    let texto = std::fs::read_to_string(&a[2]).unwrap_or_default();
    let (mut entrena, mut valida) = (Vec::new(), Vec::new());
    for (i, l) in texto.lines().filter(|l| l.contains('|')).enumerate() {
        let (p, t) = l.split_once('|').unwrap_or((l, ""));
        let caso = (p.to_string(), t.trim().to_string());
        if i % 2 == 0 {
            &mut entrena
        } else {
            &mut valida
        }
        .push(caso);
    }
    let mut azar = Azar(0x9E37_79B9_7F4A_7C15);
    let mut padre = PESOS_BASE;
    let mut mejor = puntos(&mut w, padre, &entrena);
    println!(
        "base: entrenamiento {:.3}  validación {:.3}",
        mejor,
        puntos(&mut w, padre, &valida)
    );
    let generaciones: usize = std::env::var("GENERACIONES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(25);
    for g in 0..generaciones {
        for _ in 0..6 {
            let mut hijo = padre;
            for (i, x) in hijo.iter_mut().enumerate() {
                if azar.siguiente() < 0.4 {
                    *x = (*x * (0.25 * azar.normal()).exp()).clamp(LIMITES[i].0, LIMITES[i].1);
                }
            }
            let p = puntos(&mut w, hijo, &entrena);
            if p >= mejor {
                if p > mejor {
                    println!("gen {g}: entrenamiento {p:.3}");
                }
                mejor = p;
                padre = hijo;
            }
        }
    }
    println!(
        "final: entrenamiento {:.3}  validación {:.3}",
        puntos(&mut w, padre, &entrena),
        puntos(&mut w, padre, &valida)
    );
    println!("pesos: {padre:?}");
    Some(std::process::ExitCode::SUCCESS)
}
