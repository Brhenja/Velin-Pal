use super::*;
use Intencion::*;

fn memoria_temp(nombre: &str) -> PathBuf {
    let carpeta = std::env::temp_dir().join(format!("velin-{nombre}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&carpeta);
    carpeta.join("aprendido.txt")
}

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
        ("como te va la vida", Estado),
        ("mil gracias genio", Gracias),
        ("hasta mañana", Despedida),
        ("vos quien sos", Identidad),
        ("que cosas podes hacer", Capacidades),
        ("decime algo gracioso", Chiste),
        ("sos malisimo", Queja),
        ("va a llover mañana", Internet),
        ("que hora tenes", Hora),
        ("que fecha es hoy", Fecha),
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
    let ruta = memoria_temp("corr");
    let mut c = Cerebro::nuevo(Some(ruta.clone()));
    c.aprender("mandale mecha", Nada).unwrap();
    c.aprender("mandale mecha", Abrir).unwrap();
    assert_eq!(c.pensar("mandale mecha")[0].0, Abrir);
    assert_eq!(c.aprendidas(), [("mandale mecha".to_string(), "abrir")]);
}

#[test]
fn recuerda_olvida_y_reutiliza_lo_entrenado() {
    let ruta = memoria_temp("olvida");
    let mut c = Cerebro::nuevo(Some(ruta.clone()));
    c.aprender("mandale mecha al minecraft", Abrir).unwrap();
    assert_eq!(c.pensar("mandale mecha al minecraft")[0].0, Abrir);

    // Un cerebro nuevo carga la red guardada y responde igual.
    assert!(ruta.with_file_name("red.bin").is_file());
    let mut otro = Cerebro::nuevo(Some(ruta.clone()));
    assert_eq!(otro.pensar("mandale mecha al minecraft")[0].0, Abrir);

    assert_eq!(
        otro.olvidar_ultima().unwrap().as_deref(),
        Some("mandale mecha al minecraft")
    );
    assert!(otro.aprendidas().is_empty());
    assert_ne!(otro.pensar("mandale mecha al minecraft")[0].0, Abrir);
}
