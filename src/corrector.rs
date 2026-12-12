//! Corrige errores de tipeo en las palabras que el programa conoce
//! («ordena descaras» → «ordena descargas»). Solo toca palabras casi
//! iguales a una conocida; lo demás (nombres de archivos, programas) queda.

const VOCABULARIO: &[&str] = &[
    "abri",
    "abre",
    "abrime",
    "abrir",
    "abrilo",
    "abrila",
    "busca",
    "buscame",
    "buscar",
    "encontra",
    "encontrame",
    "ubica",
    "ordena",
    "ordenar",
    "ordename",
    "acomoda",
    "acomodame",
    "organiza",
    "organizame",
    "deshace",
    "deshaz",
    "deshacer",
    "revertir",
    "revierte",
    "restaura",
    "volve",
    "atras",
    "mostrame",
    "ejecuta",
    "lanza",
    "arranca",
    "inicia",
    "prende",
    "donde",
    "esta",
    "encuentro",
    "perdi",
    "escritorio",
    "descargas",
    "documentos",
    "imagenes",
    "musica",
    "videos",
    "carpeta",
    "personal",
    "navegador",
    "calculadora",
    "terminal",
    "explorador",
    "archivo",
    "archivos",
    "foto",
    "fotos",
    "imagen",
    "video",
    "cancion",
    "documento",
    "planilla",
    "presentacion",
    "excel",
    "word",
    "pdf",
    "zip",
    "txt",
    "estaba",
    "antes",
    "como",
    "dice",
    "llamado",
    "primero",
    "segundo",
    "tercero",
    "ultimo",
    "cuanto",
    "cuantos",
    "calcula",
    "raiz",
    "cuadrada",
    "elevado",
    "hora",
    "fecha",
    "chiste",
    "gracias",
    "hola",
    "chau",
    "ayuda",
];

/// Damerau-Levenshtein (un cambio, una letra de más o de menos, o dos letras
/// seguidas intercambiadas cuentan 1).
fn distancia(a: &[char], b: &[char]) -> usize {
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, fila) in d.iter_mut().enumerate() {
        fila[0] = i;
    }
    for (j, x) in d[0].iter_mut().enumerate() {
        *x = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let costo = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + costo);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[n][m]
}

fn parecida(palabra: &str) -> Option<&'static str> {
    let chars: Vec<char> = palabra.chars().collect();
    if chars.len() < 4 || !chars.iter().all(|c| c.is_alphabetic()) {
        return None;
    }
    if VOCABULARIO.contains(&palabra) {
        return None;
    }
    let maximo = if chars.len() >= 8 { 2 } else { 1 };
    let mut mejor: Option<(usize, &'static str)> = None;
    for conocida in VOCABULARIO {
        let c: Vec<char> = conocida.chars().collect();
        if c.len().abs_diff(chars.len()) > maximo {
            continue;
        }
        let d = distancia(&chars, &c);
        if d > maximo {
            continue;
        }
        // Si dos empatan gana la primera: después las reglas deciden si sirve.
        if mejor.is_none_or(|(m, _)| d < m) {
            mejor = Some((d, conocida));
        }
    }
    mejor.map(|m| m.1)
}

/// La frase corregida, o `None` si no hubo nada que corregir.
pub fn corregir(normal: &str) -> Option<String> {
    let palabras: Vec<&str> = normal.split_whitespace().collect();
    let mut cambio = false;
    let nuevas: Vec<String> = palabras
        .iter()
        .enumerate()
        .map(|(i, p)| {
            // «cuanto s» → «cuanto es»
            if *p == "s" && i > 0 && matches!(palabras[i - 1], "cuanto" | "cual" | "que") {
                cambio = true;
                return "es".to_string();
            }
            match parecida(p) {
                Some(otra) => {
                    cambio = true;
                    otra.to_string()
                }
                None => p.to_string(),
            }
        })
        .collect();
    cambio.then(|| nuevas.join(" "))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn corrige_lo_conocido() {
        assert_eq!(
            corregir("ordena descaras").as_deref(),
            Some("ordena descargas")
        );
        assert_eq!(corregir("bsuca el pdf").as_deref(), Some("busca el pdf"));
        assert!(corregir("abir el navegador").unwrap().starts_with("abri"));
        assert_eq!(
            corregir("ordenar escritrio").as_deref(),
            Some("ordenar escritorio")
        );
    }

    #[test]
    fn no_toca_lo_desconocido_ni_lo_correcto() {
        assert_eq!(corregir("busca el zip de velin"), None);
        assert_eq!(corregir("abri paint"), None);
        assert_eq!(corregir("busca contraseñas"), None);
        assert_eq!(
            corregir("cuanto s 7 mas 7").as_deref(),
            Some("cuanto es 7 mas 7")
        );
    }
}
