//! Planificador de pedidos con varios pasos: «abrí paint y después la calculadora».
//! Parte la frase en pedidos sueltos; si cada pedazo es una orden conocida, devuelve
//! la lista en orden. Si algún pedazo no se entiende, no arma nada (nunca adivina).

use crate::apps;
use crate::orden::{self, normalizar, Orden};

const SEPARADORES: &[&str] = &[
    " y despues ",
    " y luego ",
    " y tambien ",
    " despues ",
    " luego ",
    ", y ",
    ", ",
    " y ",
];
const VERBOS: &[&str] = &[
    "abri", "abrime", "abre", "abrir", "busca", "buscame", "ordena", "ordename", "ordenar",
];

/// Los pasos (texto y orden) si la frase es un plan de dos o más pedidos conocidos.
pub fn armar(normal: &str) -> Option<Vec<(String, Orden)>> {
    let limpio = normal.trim().trim_end_matches(['.', '!', '?']).trim();
    if orden::interpretar(limpio) != Orden::Desconocida {
        return None;
    }
    let mut t = format!(" {limpio} ");
    for s in SEPARADORES {
        t = t.replace(s, "\u{1}");
    }
    let partes: Vec<&str> = t
        .split('\u{1}')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if partes.len() < 2 || partes.len() > 5 {
        return None;
    }
    let verbo = partes[0]
        .split_whitespace()
        .next()
        .filter(|v| VERBOS.contains(v));
    let conocidas = apps::conocidas();
    let mut pasos = Vec::new();
    for p in partes {
        let mut o = orden::interpretar(p);
        let mut texto = p.to_string();
        if o == Orden::Desconocida {
            // «abrí paint y la calculadora»: el segundo pedazo hereda el verbo.
            let v = verbo?;
            texto = format!("{v} {p}");
            o = orden::interpretar(&texto);
        }
        if o == Orden::Desconocida {
            return None;
        }
        // Una aplicación que no conozco no entra en un plan (se pregunta por separado).
        if let Orden::AbrirAplicacion(n) = &o {
            if apps::elegir(&conocidas, n).is_empty() {
                return None;
            }
        }
        pasos.push((normalizar(&texto), o));
    }
    Some(pasos)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn arma_planes_de_pedidos_conocidos() {
        let p = armar("abri escritorio y despues descargas").unwrap();
        assert_eq!(p.len(), 2);
        let p = armar("abri documentos y descargas").unwrap();
        assert_eq!(p.len(), 2);
        let p = armar("ordena el escritorio, luego abri descargas").unwrap();
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn no_arma_lo_que_no_entiende() {
        assert!(armar("abri paint y despues cantame una cancion").is_none());
        assert!(armar("hola como estas y que hora es").is_none());
        // Una orden suelta no es un plan.
        assert!(armar("abri descargas").is_none());
    }
}
