//! Contrastes simples y sin modelo, para lo que un modelo chico hace mal:
//! decir qué es (identidad) y dar la razón a cualquier afirmación.

const RELLENO: &[&str] = &[
    "y", "pero", "entonces", "che", "bueno", "dale", "ah", "oye", "decime", "vos",
];

/// Respuestas fijas a preguntas sobre qué soy. Mira la última oración de la frase
/// (sin «y», «pero»…); si la frase dice «humano» antes y pregunta «¿vos sos uno?»,
/// también cuenta.
pub fn identidad(normal: &str) -> Option<&'static str> {
    let n = normal.replace(['¡', '!', '¿'], "");
    let oraciones: Vec<&str> = n
        .split(['?', '.'])
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .collect();
    let ultima = oraciones.last().copied()?;
    let mut p: Vec<&str> = ultima.split_whitespace().collect();
    while p.len() > 2 && RELLENO.contains(&p[0]) && p[1] != "sos" {
        p.remove(0);
    }
    let antes_humano = oraciones.len() > 1
        && oraciones[..oraciones.len() - 1]
            .iter()
            .any(|o| o.contains("humano") || o.contains("persona"));
    let n = p.join(" ");
    let n = n.as_str();
    let tiene = |xs: &[&str]| p.iter().any(|w| xs.contains(w));
    let sos = p.len() <= 7
        && tiene(&["sos", "eres"])
        && !n.starts_with("que ")
        && !n.starts_with("quien ");
    if sos && (n.starts_with("sos mi ") || n.starts_with("eres mi ") || n.contains(" sos mi ")) {
        if tiene(&[
            "hijo", "hija", "padre", "madre", "papa", "mama", "hermano", "hermana", "novio",
            "novia", "esposo", "esposa", "marido", "mujer", "abuelo", "abuela",
        ]) {
            return Some(
                "No: soy un programa, no un familiar ni una pareja. Pero acá estoy para darte una mano.",
            );
        }
        return None;
    }
    if sos
        && (tiene(&[
            "humano", "persona", "hombre", "mujer", "vivo", "viva", "chico", "chica",
        ]) || (antes_humano && tiene(&["uno", "una"])))
    {
        return Some(
            "No: soy un programa de computadora, no una persona. Corro en tu compu y charlo con vos, pero no soy humano.",
        );
    }
    if sos
        && tiene(&[
            "robot",
            "bot",
            "maquina",
            "programa",
            "ia",
            "inteligencia",
            "artificial",
        ])
    {
        return Some(
            "Sí: soy un programa, una inteligencia artificial chica que corre en tu compu sin internet.",
        );
    }
    if sos && tiene(&["real", "reales"]) {
        return Some(
            "Soy real como programa: existo en tu compu y hago lo que sé hacer. No soy una persona.",
        );
    }
    if (n.starts_with("tenes ") || n.starts_with("tienes "))
        && tiene(&["sentimientos", "conciencia", "emociones", "cuerpo", "alma"])
    {
        return Some(
            "No sé si lo mío se parece a sentir, y no quiero afirmarte algo que no sé. Soy un programa que procesa texto.",
        );
    }
    None
}

/// «¿Seguro?», «¿en serio?»: piden confirmar lo último que dije.
pub fn pide_confirmar(normal: &str) -> bool {
    matches!(
        normal.replace(['¿', '?', '!', '¡'], "").trim(),
        "seguro"
            | "segura"
            | "estas seguro"
            | "estas segura"
            | "en serio"
            | "de verdad"
            | "segurisimo"
            | "seguro seguro"
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::orden::normalizar;

    #[test]
    fn dice_que_es_un_programa() {
        assert!(identidad(&normalizar("vos sos un humano?"))
            .unwrap()
            .starts_with("No"));
        assert!(identidad(&normalizar("¿Sos una persona?"))
            .unwrap()
            .starts_with("No"));
        assert!(identidad(&normalizar("sos un robot"))
            .unwrap()
            .starts_with("Sí"));
        assert!(identidad(&normalizar("sos mi hijo")).is_some());
        assert!(identidad(&normalizar("tenes sentimientos?")).is_some());
        assert!(identidad(&normalizar("sos mi amigo")).is_none());
        assert!(identidad(&normalizar("que es un humano")).is_none());
        // Frases con relleno y preguntas compuestas.
        assert!(identidad(&normalizar("y vos sos un humano?"))
            .unwrap()
            .starts_with("No"));
        assert!(identidad(&normalizar("Que es un humano? Vos sos uno?"))
            .unwrap()
            .starts_with("No"));
        assert!(identidad(&normalizar("pero entonces sos una persona"))
            .unwrap()
            .starts_with("No"));
        assert!(pide_confirmar(&normalizar("Seguro?")));
        assert!(pide_confirmar(&normalizar("¿en serio?")));
        assert!(!pide_confirmar(&normalizar("seguro que sí")));
    }
}
