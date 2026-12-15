//! Respuestas de charla, y el nombre de quien habla (se recuerda entre usos).

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cerebro::Intencion;
use crate::plataforma::{self, Fecha};

fn elegir<'a>(opciones: &[&'a str]) -> &'a str {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos() as usize);
    opciones[nanos % opciones.len()]
}

fn archivo_nombre() -> Option<std::path::PathBuf> {
    plataforma::carpeta_datos().map(|c| c.join("perfil.txt"))
}

pub fn nombre() -> Option<String> {
    let texto = fs::read_to_string(archivo_nombre()?).ok()?;
    let n = texto.trim();
    (!n.is_empty()).then(|| n.to_string())
}

/// Devuelve el nombre ya prolijo, o un mensaje para mostrar.
pub fn guardar_nombre(pedido: &str) -> Result<String, String> {
    let pedido = pedido.trim();
    let valido = !pedido.is_empty()
        && pedido.chars().count() <= 30
        && pedido
            .chars()
            .all(|c| c.is_alphabetic() || c == ' ' || c == '-');
    if !valido {
        return Err("Ese nombre tiene algo raro: probá solo con letras.".to_string());
    }
    let prolijo: Vec<String> = pedido
        .split_whitespace()
        .map(|p| {
            let mut letras = p.chars();
            letras
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + &letras.as_str().to_lowercase())
                .unwrap_or_default()
        })
        .collect();
    let prolijo = prolijo.join(" ");
    let archivo = archivo_nombre().ok_or("No sé dónde guardarlo.")?;
    if let Some(carpeta) = archivo.parent() {
        fs::create_dir_all(carpeta).map_err(|e| format!("No pude guardarlo: {e}"))?;
    }
    fs::write(&archivo, &prolijo).map_err(|e| format!("No pude guardarlo: {e}"))?;
    Ok(prolijo)
}

pub fn respuesta(intencion: Intencion) -> Option<String> {
    let n = nombre().map(|n| format!(", {n}")).unwrap_or_default();
    Some(match intencion {
        Intencion::Saludo => {
            elegir(&["¡Buenas", "¡Hola", "¡Ey"]).to_string()
                + &n
                + elegir(&[
                    "! ¿Qué hacemos?",
                    "! Decime qué necesitás.",
                    "! ¿En qué te doy una mano?",
                ])
        }
        Intencion::Estado => elegir(&[
            "Todo bien por acá, usando poquita RAM. ¿Y vos?",
            "Tranqui, esperando que me pidas algo. ¿Vos cómo andás?",
            "Acá, sin gastar CPU. ¿Qué necesitás?",
        ])
        .to_string(),
        Intencion::Gracias => elegir(&["¡De nada!", "Para eso estoy.", "¡Un placer!"]).to_string(),
        Intencion::Despedida => format!("¡Nos vemos{n}! Cuando quieras cerrarme, escribí «salir»."),
        Intencion::Identidad => "Soy Velin Pal: un programa escrito en Rust que corre en tu PC. Manejo carpetas, \
            archivos y programas, y te ayudo con notas, avisos y contraseñas. Tengo una red \
            neuronal propia chiquita que aprende cómo hablás; con la API puedo contestar más cosas."
            .to_string(),
        Intencion::Chiste => "Ya no cuento chistes. Pedime algo de la compu o del día a día (escribí «ayuda»).".to_string(),
        Intencion::Queja => elegir(&[
            "Perdón, sigo aprendiendo. Si algo falló, escribí «corregir» y me enseñás.",
            "Tenés razón en quejarte: soy chiquito. Con «corregir» mejoro.",
        ])
        .to_string(),
        Intencion::Internet => elegir(&[
            "Para el clima, noticias o precios puedo abrirte el navegador: «buscá el clima en google». \
             Si conectás la API (escribí «api»), también contesto con «ia <pregunta>».",
            "Eso vive en internet. Probá «buscá eso en google» y te abro el navegador, \
             o «ia <pregunta>» si tenés la API conectada.",
        ])
        .to_string(),
        Intencion::Animo => elegir(&[
            "Te leo. Si es algo pesado, hablalo con alguien de confianza; yo puedo ayudarte con la compu.",
            "Ojalá se te pase pronto. Acá estoy para lo que necesites de la compu.",
            "Gracias por contármelo. Si querés distraerte, pedime algo para hacer.",
        ])
        .to_string(),
        _ => return None,
    })
}

pub fn hora(f: &Fecha) -> String {
    let articulo = if f.hora == 1 { "Es la" } else { "Son las" };
    format!("{articulo} {:02}:{:02}.", f.hora, f.minuto)
}

pub fn fecha(f: &Fecha) -> String {
    const DIAS: [&str; 7] = [
        "domingo",
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
    ];
    const MESES: [&str; 12] = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ];
    format!(
        "Hoy es {} {} de {} de {}.",
        DIAS[(f.dia_semana % 7) as usize],
        f.dia,
        MESES[((f.mes + 11) % 12) as usize],
        f.anio
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn formatea_hora_y_fecha() {
        let f = Fecha {
            anio: 2026,
            mes: 12,
            dia: 11,
            dia_semana: 5,
            hora: 18,
            minuto: 5,
        };
        assert_eq!(hora(&f), "Son las 18:05.");
        assert_eq!(fecha(&f), "Hoy es viernes 11 de diciembre de 2026.");
        assert_eq!(hora(&Fecha { hora: 1, ..f }), "Es la 01:05.");
    }

    #[test]
    fn valida_nombres() {
        assert!(guardar_nombre("").is_err());
        assert!(guardar_nombre("a; rm -rf").is_err());
        assert!(guardar_nombre(&"x".repeat(40)).is_err());
    }
}
