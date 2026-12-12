//! Traduce el texto a una orden de una lista cerrada.
//!
//! Criterio de seguridad: ante la duda, `Desconocida`. En especial, ordenar y
//! deshacer (que van a mover archivos) no aceptan ninguna palabra que no
//! entiendan, para no ignorar un «no» o una condición.

/// Carpetas del usuario que se pueden nombrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carpeta {
    Personal,
    Escritorio,
    Descargas,
    Documentos,
    Imagenes,
    Musica,
    Videos,
}

impl Carpeta {
    pub fn nombre(self) -> &'static str {
        match self {
            Carpeta::Personal => "tu carpeta personal",
            Carpeta::Escritorio => "el Escritorio",
            Carpeta::Descargas => "Descargas",
            Carpeta::Documentos => "Documentos",
            Carpeta::Imagenes => "Imágenes",
            Carpeta::Musica => "Música",
            Carpeta::Videos => "Videos",
        }
    }
}

/// Qué se está buscando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tipo {
    Cualquiera,
    Carpeta,
    Extension(&'static str),
    /// Programas: `.exe` en Windows, archivos con permiso de ejecución en Linux.
    Ejecutable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Orden {
    Ayuda,
    Info,
    Medir,
    Salir,
    AbrirCarpeta(Carpeta),
    /// El nombre todavía no está verificado contra las aplicaciones instaladas.
    AbrirAplicacion(String),
    /// Un resultado de la última búsqueda (1 es el primero; 0 es el último).
    AbrirResultado(usize),
    Buscar {
        tipo: Tipo,
        palabras: Vec<String>,
    },
    Ordenar(Carpeta),
    /// `None`: la última operación, sin importar la carpeta.
    Deshacer(Option<Carpeta>),
    /// Pidieron borrar: Velin Pal no lo hace nunca.
    Rechazada,
    Desconocida,
}

const BORRAR: &[&str] = &[
    "borra",
    "borrar",
    "borrame",
    "borres",
    "elimina",
    "eliminar",
    "eliminame",
    "formatea",
    "formatear",
    "formateame",
    "vacia",
    "vaciar",
    "vaciame",
];
const ABRIR: &[&str] = &[
    "abri",
    "abrir",
    "abrime",
    "abre",
    "abrirme",
    "lanza",
    "lanzame",
    "ejecuta",
    "ejecutame",
    "inicia",
    "arranca",
    "arrancame",
    "prende",
    "prendeme",
    "entra",
    "metete",
];
const BUSCAR: &[&str] = &[
    "busca",
    "buscar",
    "buscame",
    "encontra",
    "encontrame",
    "ubica",
    "ubicame",
    "localiza",
    "localizame",
    "rastrea",
];
const ORDENAR: &[&str] = &[
    "ordena",
    "ordenar",
    "ordename",
    "organiza",
    "organizame",
    "acomoda",
    "acomodame",
    "clasifica",
    "clasificame",
    "limpia",
    "limpiame",
];
const DESHACER: &[&str] = &[
    "deshace",
    "deshacer",
    "deshaceme",
    "deshaz",
    "reverti",
    "revertir",
    "restaura",
    "restaurar",
];
const ARTICULOS: &[&str] = &["el", "la", "los", "las", "un", "una", "mi", "mis"];

pub fn interpretar(texto: &str) -> Orden {
    let normalizado = normalizar(texto);
    let mut palabras: Vec<&str> = normalizado
        .split_whitespace()
        .map(|p| p.trim_matches(|c: char| "¿?¡!,;:\"'«».".contains(c)))
        .filter(|p| !p.is_empty())
        .collect();

    // Muletillas de cortesía al principio o al final.
    while matches!(palabras.first(), Some(&("che" | "dale" | "porfa"))) {
        palabras.remove(0);
    }
    if palabras.starts_with(&["por", "favor"]) {
        palabras.drain(..2);
    }
    if palabras.ends_with(&["por", "favor"]) {
        palabras.truncate(palabras.len() - 2);
    }
    while matches!(palabras.last(), Some(&("porfa" | "dale"))) {
        palabras.pop();
    }

    let Some((&verbo, resto)) = palabras.split_first() else {
        return Orden::Desconocida;
    };

    if pide_borrar(&palabras) {
        return Orden::Rechazada;
    }

    match verbo {
        "ayuda" if resto.is_empty() => Orden::Ayuda,
        "info" if resto.is_empty() => Orden::Info,
        "medir" if resto.is_empty() => Orden::Medir,
        "salir" | "chau" if resto.is_empty() => Orden::Salir,
        "donde" => match resto.split_first() {
            Some((&("esta" | "estan" | "deje" | "guarde" | "quedo" | "puse" | "tengo"), r)) => {
                buscar(r)
            }
            _ => Orden::Desconocida,
        },
        "abrilo" | "abrila" | "abrelo" if resto.is_empty() => Orden::AbrirResultado(1),
        "mostrame" | "mostra" | "mostrar" | "llevame" | "anda" => {
            match carpeta(sin_preposicion(resto)) {
                Some((c, [])) => Orden::AbrirCarpeta(c),
                _ => Orden::Desconocida,
            }
        }
        "no" if resto.first() == Some(&"encuentro") => buscar(&resto[1..]),
        "perdi" => buscar(resto),
        "se" if matches!(resto, ["me", "perdio", ..]) => buscar(&resto[2..]),
        "volve" | "volver" if matches!(resto, ["atras"] | ["a", "como", ..]) => {
            Orden::Deshacer(None)
        }
        v if es_verbo(v, ABRIR) => abrir(resto),
        v if es_verbo(v, BUSCAR) => buscar(resto),
        v if es_verbo(v, ORDENAR) => ordenar(resto),
        v if es_verbo(v, DESHACER) => deshacer(resto),
        _ => Orden::Desconocida,
    }
}

/// Minúsculas y sin acentos (la ñ se conserva).
pub fn normalizar(texto: &str) -> String {
    texto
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
        .collect()
}

/// Un verbo de borrado al principio, o encadenado con «y», «pero», etc.
fn pide_borrar(palabras: &[&str]) -> bool {
    palabras.iter().enumerate().any(|(i, p)| {
        BORRAR.contains(p)
            && (i == 0 || matches!(palabras[i - 1], "y" | "despues" | "luego" | "pero"))
    })
}

/// Acepta el verbo exacto o con un solo error de tipeo.
fn es_verbo(palabra: &str, formas: &[&str]) -> bool {
    formas.contains(&palabra)
        || (palabra.chars().count() >= 5 && formas.iter().any(|f| un_error(palabra, f)))
}

/// Verdadero si se llega de `a` a `b` cambiando, agregando o quitando una letra.
fn un_error(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let iguales = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[iguales..], &b[iguales..]);
    match (ra, rb) {
        ([], []) | ([], [_]) | ([_], []) => true,
        ([_, x @ ..], [_, y @ ..]) if x == y => true,
        ([_, x @ ..], y) if x == y => true,
        (x, [_, y @ ..]) => x == y,
        _ => false,
    }
}

fn sin_articulos<'a>(mut palabras: &'a [&'a str]) -> &'a [&'a str] {
    while palabras.first().is_some_and(|p| ARTICULOS.contains(p)) {
        palabras = &palabras[1..];
    }
    palabras
}

/// Reconoce una carpeta al principio y devuelve lo que sobra.
fn carpeta<'a>(palabras: &'a [&'a str]) -> Option<(Carpeta, &'a [&'a str])> {
    let mut p = sin_articulos(palabras);
    if p.first() == Some(&"carpeta") {
        p = &p[1..];
        if p.first() == Some(&"de") {
            p = &p[1..];
        }
    }
    let (&primera, resto) = p.split_first()?;
    let carpeta = match primera {
        "personal" => Carpeta::Personal,
        "escritorio" => Carpeta::Escritorio,
        "descargas" => Carpeta::Descargas,
        "documentos" => Carpeta::Documentos,
        "imagenes" => Carpeta::Imagenes,
        "musica" => Carpeta::Musica,
        "videos" => Carpeta::Videos,
        _ => return None,
    };
    Some((carpeta, resto))
}

fn sin_preposicion<'a>(palabras: &'a [&'a str]) -> &'a [&'a str] {
    match palabras {
        ["a" | "al" | "en", resto @ ..] => resto,
        _ => palabras,
    }
}

/// «el primero», «el 2», «el último».
fn ordinal(palabra: &str) -> Option<usize> {
    Some(match palabra {
        "primero" | "primera" => 1,
        "segundo" | "segunda" => 2,
        "tercero" | "tercera" => 3,
        "cuarto" | "cuarta" => 4,
        "quinto" | "quinta" => 5,
        "ultimo" | "ultima" => 0,
        n => n.parse().ok().filter(|n| (1..=20).contains(n))?,
    })
}

fn abrir(resto: &[&str]) -> Orden {
    let resto = sin_preposicion(resto);
    if let Some((c, [])) = carpeta(resto) {
        return Orden::AbrirCarpeta(c);
    }
    let nombre = sin_articulos(resto);
    if let [solo] = nombre {
        if let Some(n) = ordinal(solo) {
            return Orden::AbrirResultado(n);
        }
    }
    // «abrí paint y …» son dos pedidos: todavía no se encadenan.
    if nombre.is_empty() || nombre.iter().any(|p| matches!(*p, "y" | "pero" | "no")) {
        return Orden::Desconocida;
    }
    Orden::AbrirAplicacion(nombre.join(" "))
}

fn buscar(resto: &[&str]) -> Orden {
    let mut tipo = Tipo::Cualquiera;
    let mut palabras = Vec::new();

    for (i, &p) in sin_articulos(resto).iter().enumerate() {
        // El tipo solo se reconoce en la primera palabra: «el zip de mods».
        if i == 0 {
            let reconocido = match p {
                "carpeta" => Some(Tipo::Carpeta),
                "pdf" => Some(Tipo::Extension("pdf")),
                "txt" => Some(Tipo::Extension("txt")),
                "zip" => Some(Tipo::Extension("zip")),
                "rar" => Some(Tipo::Extension("rar")),
                "jar" => Some(Tipo::Extension("jar")),
                "exe" => Some(Tipo::Extension("exe")),
                "docx" => Some(Tipo::Extension("docx")),
                _ => None,
            };
            if let Some(t) = reconocido {
                tipo = t;
                continue;
            }
            if p == "archivo" {
                continue;
            }
        }
        // Palabras de enlace, solo antes del nombre.
        let enlace = matches!(p, "de" | "del" | "que" | "dice" | "llamado" | "llamada")
            || matches!(p, "se" | "llama")
            || ARTICULOS.contains(&p);
        if !(palabras.is_empty() && enlace) {
            palabras.push(p.to_string());
        }
    }

    if palabras.is_empty() && tipo == Tipo::Cualquiera {
        return Orden::Desconocida;
    }
    Orden::Buscar { tipo, palabras }
}

fn ordenar(resto: &[&str]) -> Orden {
    match carpeta(resto) {
        // Se acepta «pero guardá cómo está ahora por las dudas»: siempre se
        // guarda para poder deshacer.
        Some((c, sobra)) if solo_pide_respaldo(sobra) => Orden::Ordenar(c),
        _ => Orden::Desconocida,
    }
}

fn solo_pide_respaldo(sobra: &[&str]) -> bool {
    if sobra.is_empty() {
        return true;
    }
    matches!(sobra[0], "pero" | "y")
        && sobra.iter().any(|p| matches!(*p, "guarda" | "guardame"))
        && sobra.iter().all(|p| {
            matches!(
                *p,
                "pero" | "y" | "guarda" | "guardame" | "como" | "esta" | "estaba" | "ahora"
            ) || matches!(*p, "antes" | "por" | "las" | "dudas")
        })
}

fn deshacer(resto: &[&str]) -> Orden {
    // «la ordenada de escritorio», «lo último».
    let mut p = sin_articulos(resto);
    if matches!(p.first(), Some(&("lo" | "eso"))) {
        p = &p[1..];
    }
    if matches!(p.first(), Some(&("ultimo" | "ultima"))) {
        p = &p[1..];
    }
    if matches!(
        p.first(),
        Some(&("ordenada" | "orden" | "ordenamiento" | "cambio"))
    ) {
        p = &p[1..];
    }
    if matches!(p.first(), Some(&("de" | "del" | "en"))) {
        p = &p[1..];
    }
    if p.is_empty() {
        return Orden::Deshacer(None);
    }
    match carpeta(p) {
        Some((c, [])) => Orden::Deshacer(Some(c)),
        _ => Orden::Desconocida,
    }
}

#[cfg(test)]
mod pruebas;
