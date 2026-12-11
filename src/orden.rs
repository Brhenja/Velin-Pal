//! Traduce el texto a una orden de una lista cerrada.

#[derive(Debug, PartialEq, Eq)]
pub enum Orden {
    Ayuda,
    Info,
    Medir,
    Salir,
    Desconocida,
}

pub fn interpretar(texto: &str) -> Orden {
    match texto.trim().to_lowercase().as_str() {
        "ayuda" => Orden::Ayuda,
        "info" => Orden::Info,
        "medir" => Orden::Medir,
        "salir" | "chau" => Orden::Salir,
        _ => Orden::Desconocida,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reconoce_ordenes_con_espacios_y_mayusculas() {
        assert_eq!(interpretar("  AYUDA \r\n"), Orden::Ayuda);
        assert_eq!(interpretar("Info"), Orden::Info);
        assert_eq!(interpretar("medir\n"), Orden::Medir);
        assert_eq!(interpretar("chau"), Orden::Salir);
    }

    #[test]
    fn lo_demas_es_desconocido() {
        assert_eq!(interpretar("borrá todo"), Orden::Desconocida);
        assert_eq!(interpretar("info; rm -rf /"), Orden::Desconocida);
        assert_eq!(interpretar(""), Orden::Desconocida);
    }
}
