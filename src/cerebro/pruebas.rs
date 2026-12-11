use super::*;
use Intencion::*;

#[test]
fn aprende_los_ejemplos_base() {
    let mut c = Cerebro::nuevo(None);
    let total = leer(BASE).count();
    let bien = leer(BASE)
        .filter(|(clase, f)| c.pensar(f)[0].0 == TODAS[*clase].0)
        .count();
    assert!(bien * 100 >= total * 95, "{bien} de {total}");
}

/// Frases que NO están en los ejemplos. Muestra el acierto real
/// (`cargo test -- --nocapture`); el mínimo exigido es modesto.
#[test]
fn frases_nuevas() {
    let casos = [
        ("necesito abrir el thorium", Abrir),
        ("quiero jugar, arranca el launcher", Abrir),
        ("mostrame las descargas", Abrir),
        ("donde habre dejado el zip", Buscar),
        ("no encuentro mi tarea de historia", Buscar),
        ("fijate donde esta la foto del perro", Buscar),
        ("mi escritorio es un desastre", Ordenar),
        ("acomodame un poco las descargas", Ordenar),
        ("volve todo como antes", Deshacer),
        ("me arrepenti de ordenar", Deshacer),
        ("holis", Saludo),
        ("buenas como va", Saludo),
        ("mil gracias genio", Gracias),
        ("vos quien sos", Identidad),
        ("que cosas podes hacer", Identidad),
        ("va a llover mañana", Nada),
        ("cantame una cancion", Nada),
    ];
    let mut c = Cerebro::nuevo(None);
    let mut bien = 0;
    for (frase, esperada) in casos {
        let (dio, p) = c.pensar(frase)[0];
        if dio == esperada {
            bien += 1;
        } else {
            println!("falló: «{frase}» → {dio:?} ({:.0} %)", p * 100.0);
        }
    }
    println!("frases nuevas: {bien} de {}", casos.len());
    assert!(bien * 100 >= casos.len() * 60);
}

#[test]
fn la_ultima_correccion_gana() {
    let ruta = std::env::temp_dir().join(format!("velin-corr-{}.txt", std::process::id()));
    let mut c = Cerebro::nuevo(Some(ruta.clone()));
    c.aprender("mandale mecha", Nada).unwrap();
    c.aprender("mandale mecha", Abrir).unwrap();
    assert_eq!(c.pensar("mandale mecha")[0].0, Abrir);
    let _ = fs::remove_file(ruta);
}

#[test]
fn recuerda_una_correccion() {
    let ruta = std::env::temp_dir().join(format!("velin-pal-{}.txt", std::process::id()));
    let mut c = Cerebro::nuevo(Some(ruta.clone()));
    c.aprender("mandale mecha al minecraft", Abrir).unwrap();
    assert_eq!(c.pensar("mandale mecha al minecraft")[0].0, Abrir);
    let _ = fs::remove_file(ruta);
}
