//! Recordatorios con fecha y hora («recordame mañana a las 9 llamar al banco»).
//! Se guardan en `recordatorios.txt` (solo se agrega) y sobreviven al reinicio.

use crate::archivo_datos;
use crate::orden::normalizar;
use crate::plataforma::{self, Fecha};
use std::fs;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

const DIAS: [&str; 7] = [
    "domingo",
    "lunes",
    "martes",
    "miercoles",
    "jueves",
    "viernes",
    "sabado",
];
const DIAS_CORTOS: [&str; 7] = ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"];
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

/// Días desde 1970-01-01 (calendario gregoriano).
pub fn dias_desde_epoca(anio: i32, mes: u32, dia: u32) -> i64 {
    let y = i64::from(anio) - i64::from(mes <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(mes) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(dia) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_desde_dias(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((y + i64::from(m <= 2)) as i32, m, d)
}

pub fn ahora_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Segundos de diferencia entre la hora local y UTC (redondeado a 15 minutos).
pub fn desfase_local() -> i64 {
    let Some(f) = plataforma::ahora() else {
        return 0;
    };
    let local = dias_desde_epoca(f.anio, f.mes, f.dia) * 86_400
        + i64::from(f.hora) * 3600
        + i64::from(f.minuto) * 60;
    let d = local - ahora_unix();
    (d as f64 / 900.0).round() as i64 * 900
}

fn hora_de(w: &str) -> Option<(u32, u32)> {
    let sin = w.trim_end_matches(|c: char| c.is_alphabetic());
    let (h, m) = match sin.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (sin.parse::<u32>().ok()?, 0),
    };
    let resto = &w[sin.len()..];
    (h < 24 && m < 60 && matches!(resto, "" | "h" | "hs" | "hr" | "hrs")).then_some((h, m))
}

/// Interpreta el pedido. Devuelve el instante (segundos UNIX) y el texto a recordar.
pub fn interpretar(
    original: &str,
    normal: &str,
    ahora: Fecha,
    desfase: i64,
) -> Option<(i64, String)> {
    let o: Vec<&str> = original.split_whitespace().collect();
    let limpio = normal
        .replace(['¿', '?', '!', '¡', ','], "")
        .replace('ñ', "n");
    let n: Vec<&str> = limpio.split_whitespace().collect();
    if o.len() != n.len() || n.is_empty() {
        return None;
    }
    let pide = matches!(
        n[0],
        "recordame" | "avisame" | "recordarme" | "agendame" | "recorda"
    ) || (n.contains(&"recordatorio")
        && matches!(
            n[0],
            "poneme" | "ponme" | "creame" | "crea" | "haceme" | "agrega" | "agregame" | "agenda"
        ));
    if !pide {
        return None;
    }
    let mut usado = vec![false; n.len()];
    usado[0] = true;

    // Fecha
    let hoy = dias_desde_epoca(ahora.anio, ahora.mes, ahora.dia);
    let mut dia: Option<i64> = None;
    let mut semana_proxima = false;
    let mut por_semana = false;
    let mut i = 1;
    while i < n.len() {
        let w = n[i];
        let sig = n.get(i + 1).copied();
        if w == "manana" && dia.is_none() {
            // «de la mañana» es parte de la hora, no un día.
            if !(i >= 2 && n[i - 1] == "la" && n[i - 2] == "de") {
                dia = Some(hoy + 1);
                usado[i] = true;
            }
        } else if w == "hoy" {
            dia = Some(hoy);
            usado[i] = true;
        } else if w == "pasado" && sig == Some("manana") {
            dia = Some(hoy + 2);
            usado[i] = true;
            usado[i + 1] = true;
            i += 1;
        } else if let Some(d) = DIAS.iter().position(|d| *d == w) {
            let mut delta = (d as i64 - i64::from(ahora.dia_semana)).rem_euclid(7);
            if i > 0 && matches!(n[i - 1], "proximo" | "que") && n.get(i + 1) == Some(&"viene") {
                semana_proxima = true;
            }
            if delta == 0 && semana_proxima {
                delta = 7;
            }
            dia = Some(hoy + delta);
            por_semana = true;
            usado[i] = true;
            if i > 0 && matches!(n[i - 1], "el" | "este" | "proximo") {
                usado[i - 1] = true;
            }
        } else if w == "el" || w == "este" {
            // «el 20», «el 20 de diciembre»
            if let Some(num) = sig
                .and_then(|x| x.parse::<u32>().ok())
                .filter(|d| (1..=31).contains(d))
            {
                let mut mes = ahora.mes;
                let mut anio = ahora.anio;
                let mut consumido = 2;
                if n.get(i + 2) == Some(&"de") {
                    if let Some(m) = n.get(i + 3).and_then(|x| MESES.iter().position(|y| y == x)) {
                        mes = m as u32 + 1;
                        consumido = 4;
                        if dias_desde_epoca(anio, mes, num) < hoy {
                            anio += 1;
                        }
                    }
                } else if num < ahora.dia {
                    mes += 1;
                    if mes > 12 {
                        mes = 1;
                        anio += 1;
                    }
                }
                dia = Some(dias_desde_epoca(anio, mes, num));
                for k in 0..consumido {
                    usado[i + k] = true;
                }
                i += consumido - 1;
            }
        }
        i += 1;
    }

    // Hora
    let mut hora: Option<(u32, u32)> = None;
    let mut i = 1;
    while i < n.len() {
        let mut ini = None;
        if n[i] == "a" && matches!(n.get(i + 1), Some(&("la" | "las"))) {
            if let Some(x) = n.get(i + 2) {
                let h = if *x == "una" {
                    Some((1, 0))
                } else {
                    hora_de(x)
                };
                if let Some(h) = h {
                    hora = Some(h);
                    ini = Some(i);
                    usado[i] = true;
                    usado[i + 1] = true;
                    usado[i + 2] = true;
                    i += 2;
                }
            }
        } else if n[i].contains(':') {
            if let Some(h) = hora_de(n[i]) {
                hora = Some(h);
                ini = Some(i);
                usado[i] = true;
            }
        }
        if ini.is_some() {
            // «y media», «y cuarto», «hs», «de la tarde»…
            loop {
                let (a, b, c) = (
                    n.get(i + 1).copied(),
                    n.get(i + 2).copied(),
                    n.get(i + 3).copied(),
                );
                match (a, b, c) {
                    (Some("y"), Some("media"), _) => {
                        hora = hora.map(|(h, _)| (h, 30));
                        for k in 1..=2 {
                            usado[i + k] = true;
                        }
                        i += 2;
                    }
                    (Some("y"), Some("cuarto"), _) => {
                        hora = hora.map(|(h, _)| (h, 15));
                        for k in 1..=2 {
                            usado[i + k] = true;
                        }
                        i += 2;
                    }
                    (Some("en"), Some("punto"), _) => {
                        for k in 1..=2 {
                            usado[i + k] = true;
                        }
                        i += 2;
                    }
                    (Some("hs" | "h" | "horas" | "hrs"), _, _) => {
                        usado[i + 1] = true;
                        i += 1;
                    }
                    (
                        Some("de"),
                        Some("la"),
                        Some(parte @ ("manana" | "tarde" | "noche" | "madrugada")),
                    ) => {
                        if let Some((h, m)) = hora {
                            hora = Some(match parte {
                                "tarde" | "noche" if h < 12 => (h + 12, m),
                                "noche" if h == 12 => (0, m),
                                _ => (h, m),
                            });
                        }
                        for k in 1..=3 {
                            usado[i + k] = true;
                        }
                        i += 3;
                    }
                    _ => break,
                }
            }
            break;
        }
        i += 1;
    }

    if dia.is_none() && hora.is_none() {
        return None;
    }
    let (h, m) = hora.unwrap_or((9, 0));
    let ahora_local = hoy * 86_400 + i64::from(ahora.hora) * 3600 + i64::from(ahora.minuto) * 60;
    let dia_final = dia.unwrap_or(hoy);
    let mut local = dia_final * 86_400 + i64::from(h) * 3600 + i64::from(m) * 60;
    if local <= ahora_local {
        if dia.is_none() {
            // Solo la hora y ya pasó: es la de mañana.
            local += 86_400;
        } else if por_semana && !n.contains(&"hoy") {
            // «el martes» dicho un martes después de esa hora: el que viene.
            local += 7 * 86_400;
        } else {
            return None;
        }
    }

    // Lo que queda es lo que hay que recordar.
    let mut texto: Vec<&str> = Vec::new();
    for (k, w) in o.iter().enumerate() {
        if !usado[k] {
            texto.push(w);
        }
    }
    while texto.first().is_some_and(|w| {
        matches!(
            normalizar(w).as_str(),
            "que" | "de" | "para" | "me" | "un" | "una" | "recordatorio" | "poneme" | "y" | "algo"
        )
    }) {
        texto.remove(0);
    }
    let texto = texto.join(" ");
    let texto: String = texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect();
    let texto = if texto.trim().is_empty() {
        "Recordatorio".to_string()
    } else {
        texto.trim().to_string()
    };
    Some((local - desfase, texto))
}

/// «lun 21/12 09:00»
pub fn mostrar(unix: i64, desfase: i64) -> String {
    let local = unix + desfase;
    let dias = local.div_euclid(86_400);
    let seg = local.rem_euclid(86_400);
    let (_, m, d) = civil_desde_dias(dias);
    let semana = (dias + 4).rem_euclid(7) as usize;
    format!(
        "{} {d:02}/{m:02} {:02}:{:02}",
        DIAS_CORTOS[semana],
        seg / 3600,
        seg % 3600 / 60
    )
}

// ----------------------------------------------------------------- Archivos

pub struct Recordatorio {
    pub id: usize,
    pub cuando: i64,
    pub texto: String,
    pub hecho: bool,
}

pub fn agregar(cuando: i64, texto: &str) -> Result<usize, String> {
    let ruta = archivo_datos("recordatorios.txt").ok_or("No encuentro dónde guardar.")?;
    if let Some(d) = ruta.parent() {
        let _ = fs::create_dir_all(d);
    }
    let id = fs::read_to_string(&ruta).map_or(0, |t| t.lines().count()) + 1;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
        .map_err(|e| e.to_string())?;
    writeln!(f, "{cuando}|{}", texto.replace(['\n', '\r'], " ")).map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn cerrar(id: usize) -> Result<(), String> {
    let ruta = archivo_datos("recordatorios_hechos.txt").ok_or("No encuentro dónde guardar.")?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta)
        .map_err(|e| e.to_string())?;
    writeln!(f, "{id}").map_err(|e| e.to_string())
}

pub fn leer() -> Vec<Recordatorio> {
    let hechos: Vec<usize> = archivo_datos("recordatorios_hechos.txt")
        .and_then(|r| fs::read_to_string(r).ok())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    archivo_datos("recordatorios.txt")
        .and_then(|r| fs::read_to_string(r).ok())
        .unwrap_or_default()
        .lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let (c, t) = l.split_once('|')?;
            Some(Recordatorio {
                id: i + 1,
                cuando: c.parse().ok()?,
                texto: t.to_string(),
                hecho: hechos.contains(&(i + 1)),
            })
        })
        .collect()
}

/// Los vencidos que todavía no se avisaron; los marca como hechos.
pub fn vencidos() -> Vec<Recordatorio> {
    let ahora = ahora_unix();
    let mut salida = Vec::new();
    for r in leer() {
        if !r.hecho && r.cuando <= ahora && cerrar(r.id).is_ok() {
            salida.push(r);
        }
    }
    salida
}

#[cfg(test)]
mod pruebas {
    use super::*;

    // Martes 2026-12-15, 10:30.
    const HOY: Fecha = Fecha {
        anio: 2026,
        mes: 12,
        dia: 15,
        dia_semana: 2,
        hora: 10,
        minuto: 30,
    };

    fn r(t: &str) -> Option<(i64, String)> {
        interpretar(t, &normalizar(t), HOY, 0)
    }

    fn a_texto(x: Option<(i64, String)>) -> Option<(String, String)> {
        x.map(|(u, t)| (mostrar(u, 0), t))
    }

    #[test]
    fn calendario() {
        assert_eq!(dias_desde_epoca(1970, 1, 1), 0);
        assert_eq!(
            civil_desde_dias(dias_desde_epoca(2026, 12, 15)),
            (2026, 12, 15)
        );
        assert_eq!(
            civil_desde_dias(dias_desde_epoca(2024, 2, 29)),
            (2024, 2, 29)
        );
        assert_eq!((dias_desde_epoca(2026, 12, 15) + 4).rem_euclid(7), 2);
    }

    #[test]
    fn fechas_y_horas() {
        assert_eq!(
            a_texto(r("recordame mañana a las 9 llamar al banco")),
            Some(("mié 16/12 09:00".into(), "llamar al banco".into()))
        );
        assert_eq!(
            a_texto(r("recordame hoy a las 18:30 sacar la ropa")),
            Some(("mar 15/12 18:30".into(), "sacar la ropa".into()))
        );
        assert_eq!(
            a_texto(r("avisame el viernes a las 8 de la noche que juega Boca")),
            Some(("vie 18/12 20:00".into(), "juega Boca".into()))
        );
        assert_eq!(
            a_texto(r("recordame el 20 de diciembre a las 21hs la cena")),
            Some(("dom 20/12 21:00".into(), "la cena".into()))
        );
        assert_eq!(
            a_texto(r("recordame a las 10 y media tomar agua")),
            Some(("mié 16/12 10:30".into(), "tomar agua".into()))
        );
        assert_eq!(
            a_texto(r("recordame pasado mañana pagar la luz")),
            Some(("jue 17/12 09:00".into(), "pagar la luz".into()))
        );
        assert_eq!(
            a_texto(r("recordame el martes a las 9 ir al médico")),
            Some(("mar 22/12 09:00".into(), "ir al médico".into()))
        );
        assert_eq!(r("recordame hoy a las 8 algo"), None);
        assert_eq!(r("recordame comprar pan"), None);
        assert_eq!(r("anotá comprar pan"), None);
    }

    #[test]
    fn el_desfase_se_aplica() {
        // 09:00 local con UTC-3 son las 12:00 UTC.
        let (u, _) = interpretar(
            "recordame mañana a las 9 x",
            "recordame manana a las 9 x",
            HOY,
            -3 * 3600,
        )
        .unwrap();
        assert_eq!(mostrar(u, 0), "mié 16/12 12:00");
        assert_eq!(mostrar(u, -3 * 3600), "mié 16/12 09:00");
    }
}
