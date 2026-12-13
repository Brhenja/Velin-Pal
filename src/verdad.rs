//! Contrastes simples y sin modelo, para lo que un modelo chico hace mal:
//! decir qué es (identidad) y dar la razón a cualquier afirmación.

/// Respuestas fijas a preguntas sobre qué soy.
pub fn identidad(normal: &str) -> Option<&'static str> {
    let n = normal.replace(['¿', '?', '!', '¡'], "");
    let n = n.trim();
    let p: Vec<&str> = n.split_whitespace().collect();
    let tiene = |xs: &[&str]| p.iter().any(|w| xs.contains(w));
    let sos = matches!(p.first().copied(), Some("sos" | "eres" | "vos" | "tu"))
        && p.len() <= 6
        && tiene(&["sos", "eres"]);
    if p.len() >= 3 && n.starts_with("sos mi ") || n.starts_with("eres mi ") {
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
        && tiene(&[
            "humano", "persona", "hombre", "mujer", "vivo", "viva", "chico", "chica",
        ])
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

fn numeros(t: &str) -> Vec<String> {
    t.split(|c: char| !c.is_ascii_digit())
        .filter(|n| n.len() >= 2)
        .map(str::to_string)
        .collect()
}

/// Qué se puede decir de una afirmación frente al texto de un artículo.
#[derive(Debug, PartialEq)]
pub enum Veredicto {
    /// Las cifras que dijo están en el texto.
    Coincide,
    /// El texto da otras cifras del mismo tipo: no coincide.
    NoCoincide,
    /// El texto no habla de eso: no se puede confirmar (y no se da por cierto).
    NoSe(String),
}

/// ¿Lo que afirmó quien habla coincide con el texto del artículo?
/// `None` si no hay nada para contrastar (sin cifras, o es una pregunta).
pub fn contrasta(afirmacion: &str, intro: &str) -> Option<Veredicto> {
    if afirmacion.contains('?') || afirmacion.split_whitespace().count() > 20 {
        return None;
    }
    let dichos = numeros(afirmacion);
    if dichos.is_empty() {
        return None;
    }
    let del_texto = numeros(intro);
    let a = crate::orden::normalizar(afirmacion);
    let i = crate::orden::normalizar(intro);
    let dice_antes = a.contains("antes de cristo")
        || a.contains("a.c")
        || a.contains(" ac ")
        || a.ends_with(" ac");
    let texto_antes = i.contains("a. c.") || i.contains("a.c.") || i.contains("antes de cristo");
    if dichos.iter().all(|n| del_texto.contains(n)) && (!dice_antes || texto_antes) {
        return Some(Veredicto::Coincide);
    }
    // Solo se contradice con cifras de la misma clase (años de 4 cifras o menos): si
    // el texto trae años y ninguno es el dicho, no coincide.
    let anios = |v: &[String]| v.iter().filter(|n| n.len() == 4).count();
    if dichos.iter().any(|n| n.len() == 4)
        && anios(&del_texto) > 0
        && dichos
            .iter()
            .filter(|n| n.len() == 4)
            .all(|n| !del_texto.contains(n))
    {
        return Some(Veredicto::NoCoincide);
    }
    if dice_antes && !texto_antes && anios(&del_texto) > 0 {
        return Some(Veredicto::NoCoincide);
    }
    Some(Veredicto::NoSe(dichos.join(", ")))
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
    }

    #[test]
    fn contrasta_lo_afirmado() {
        use Veredicto::*;
        let intro = "Wikipedia es una enciclopedia libre. Se fundó el 15 de enero de 2001.";
        assert_eq!(contrasta("se fundo en 2001", intro), Some(Coincide));
        assert_eq!(contrasta("se fundo en 1504", intro), Some(NoCoincide));
        assert_eq!(
            contrasta("se fundo en 1504 antes de cristo", intro),
            Some(NoCoincide)
        );
        assert_eq!(
            contrasta("se fundo en 2001 antes de cristo", intro),
            Some(NoCoincide)
        );
        assert_eq!(contrasta("cuando se fundo?", intro), None);
        assert_eq!(contrasta("me gusta", intro), None);
        // Si el texto no tiene años, no se puede confirmar ni negar: no se da por cierto.
        let sin = "Es una organización sin ánimo de lucro.";
        assert!(matches!(contrasta("se fundo en 2001", sin), Some(NoSe(_))));
    }
}
