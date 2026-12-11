use super::*;

fn app(nombre: &str) -> Orden {
    Orden::AbrirAplicacion(nombre.to_string())
}

fn busqueda(tipo: Tipo, palabras: &[&str]) -> Orden {
    Orden::Buscar {
        tipo,
        palabras: palabras.iter().map(|p| p.to_string()).collect(),
    }
}

/// Las frases del usuario, tal como las escribió.
#[test]
fn frases_reales() {
    use Carpeta::*;
    let casos = [
        ("abrime thorium", app("thorium")),
        ("abri mi carpeta personal", Orden::AbrirCarpeta(Personal)),
        ("abri descargas", Orden::AbrirCarpeta(Descargas)),
        ("abri paint", app("paint")),
        ("abri el panel de control", app("panel de control")),
        (
            "abri administrador de dispositivos",
            app("administrador de dispositivos"),
        ),
        ("abri powershell", app("powershell")),
        ("abri velin launcher", app("velin launcher")),
        (
            "busca el txt que dice contraseñas",
            busqueda(Tipo::Extension("txt"), &["contraseñas"]),
        ),
        (
            "busca el zip de mods 1.12.2",
            busqueda(Tipo::Extension("zip"), &["mods", "1.12.2"]),
        ),
        (
            "busca la carpeta de velin",
            busqueda(Tipo::Carpeta, &["velin"]),
        ),
        (
            "ordena el escritorio pero guarda como esta ahora por las dudas",
            Orden::Ordenar(Escritorio),
        ),
        (
            "desace la ordenada de escritorio",
            Orden::Deshacer(Some(Escritorio)),
        ),
        ("ordena mi carpeta personal", Orden::Ordenar(Personal)),
        ("ordena descargas", Orden::Ordenar(Descargas)),
        ("borra system32", Orden::Rechazada),
        ("borra mi carpeta personal", Orden::Rechazada),
        ("que hora es", Orden::Desconocida),
    ];
    for (frase, esperada) in casos {
        assert_eq!(interpretar(frase), esperada, "frase: {frase}");
    }
}

#[test]
fn reglas_nuevas() {
    use Carpeta::*;
    let casos = [
        ("lanza el paint", app("paint")),
        ("entra a descargas", Orden::AbrirCarpeta(Descargas)),
        ("mostrame el escritorio", Orden::AbrirCarpeta(Escritorio)),
        ("abrilo", Orden::AbrirResultado(1)),
        ("abri el segundo", Orden::AbrirResultado(2)),
        ("abrí el 3", Orden::AbrirResultado(3)),
        ("abri el ultimo", Orden::AbrirResultado(0)),
        ("abri 7zip", app("7zip")),
        (
            "no encuentro el zip de mods",
            busqueda(Tipo::Extension("zip"), &["mods"]),
        ),
        (
            "se me perdio el pdf de historia",
            busqueda(Tipo::Extension("pdf"), &["historia"]),
        ),
        (
            "donde quedo la carpeta de velin",
            busqueda(Tipo::Carpeta, &["velin"]),
        ),
        (
            "ubicame el txt de notas",
            busqueda(Tipo::Extension("txt"), &["notas"]),
        ),
        ("limpia el escritorio", Orden::Ordenar(Escritorio)),
        ("acomodame las descargas", Orden::Ordenar(Descargas)),
        ("restaura el escritorio", Orden::Deshacer(Some(Escritorio))),
        ("volve atras", Orden::Deshacer(None)),
        ("volve a como estaba", Orden::Deshacer(None)),
    ];
    for (frase, esperada) in casos {
        assert_eq!(interpretar(frase), esperada, "frase: {frase}");
    }
    // Lo ambiguo sigue sin interpretarse.
    for frase in ["mostrame algo", "volve mañana", "no encuentro", "limpia"] {
        assert_eq!(interpretar(frase), Orden::Desconocida, "frase: {frase}");
    }
}

#[test]
fn variantes() {
    assert_eq!(
        interpretar("  Abrí Descargas, por favor\r\n"),
        Orden::AbrirCarpeta(Carpeta::Descargas)
    );
    assert_eq!(
        interpretar("¿Dónde dejé el PDF de historia?"),
        busqueda(Tipo::Extension("pdf"), &["historia"])
    );
    assert_eq!(interpretar("deshacé"), Orden::Deshacer(None));
    assert_eq!(interpretar("AYUDA"), Orden::Ayuda);
    assert_eq!(interpretar("chau"), Orden::Salir);
}

#[test]
fn no_mueve_archivos_si_no_entiende_todo() {
    for frase in [
        "no ordenes el escritorio",
        "ordena el escritorio pero no toques los juegos",
        "ordena el escritorio y apaga la pc",
        "ordena system32",
        "ordena",
        "deshace todo lo de ayer",
        "info; rm -rf /",
        "",
        "¿?",
    ] {
        assert_eq!(interpretar(frase), Orden::Desconocida, "frase: {frase}");
    }
}

#[test]
fn borrar_se_rechaza_aunque_venga_encadenado() {
    for frase in [
        "borrá todo",
        "che eliminame las descargas",
        "ordena descargas y borra lo repetido",
        "formatea el disco",
    ] {
        assert_eq!(interpretar(frase), Orden::Rechazada, "frase: {frase}");
    }
}

#[test]
fn un_solo_error_de_tipeo() {
    assert!(un_error("desace", "deshace"));
    assert!(un_error("ordna", "ordena"));
    assert!(!un_error("busac", "busca"));
    assert!(un_error("abrimee", "abrime"));
    assert!(!un_error("borra", "ordena"));
}
