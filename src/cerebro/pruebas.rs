use super::*;

const PRUEBA: &str = include_str!("../../tools/prueba.txt");

fn memoria_temp(nombre: &str) -> PathBuf {
    let carpeta = std::env::temp_dir().join(format!("velin-{nombre}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&carpeta);
    carpeta.join("aprendido.txt")
}

#[test]
fn las_clases_coinciden_con_el_modelo() {
    for (i, (_, nombre)) in TODAS.iter().enumerate() {
        assert_eq!(*nombre, CLASES[i]);
    }
}

/// Frases escritas a mano, que no vienen del generador. Muestra el acierto
/// real (`cargo test -- --nocapture`).
#[test]
fn frases_a_mano() {
    let mut c = Cerebro::nuevo(None);
    let casos: Vec<_> = leer(PRUEBA).collect();
    let mut bien = 0;
    for (clase, frase) in &casos {
        let (dio, p) = c.pensar(frase)[0];
        if dio == TODAS[*clase].0 {
            bien += 1;
        } else {
            println!("falló: «{frase}» → {dio:?} ({:.0} %)", p * 100.0);
        }
    }
    println!("frases a mano: {bien} de {}", casos.len());
    assert!(bien * 100 >= casos.len() * 95, "{bien} de {}", casos.len());
}

#[test]
fn lo_que_enseñas_gana_sobre_el_modelo() {
    let ruta = memoria_temp("memoria");
    let mut c = Cerebro::nuevo(Some(ruta.clone()));
    // El modelo la ve como charla; la corrección manda.
    let frase = "tirame la bananera espacial";
    assert_ne!(c.pensar(frase)[0].0, Intencion::Buscar, "ya la sabía");
    c.aprender(frase, Intencion::Buscar).unwrap();
    assert_eq!(c.pensar(frase)[0].0, Intencion::Buscar);
    // Con un error de tipeo, también.
    assert_eq!(
        c.pensar("tirame la bananera espacail")[0].0,
        Intencion::Buscar
    );

    // Dura entre usos.
    let mut otro = Cerebro::nuevo(Some(ruta.clone()));
    assert_eq!(otro.pensar(frase)[0].0, Intencion::Buscar);

    // Lo último que se enseñó de una frase es lo que vale.
    c.aprender(frase, Intencion::Chiste).unwrap();
    assert_eq!(c.pensar(frase)[0].0, Intencion::Chiste);

    // Y se puede olvidar.
    assert_eq!(
        c.olvidar_ultima().unwrap().as_deref(),
        Some(limpiar(frase).as_str())
    );
    assert_ne!(c.pensar(frase)[0].0, Intencion::Chiste);
    fs::remove_dir_all(ruta.parent().unwrap()).unwrap();
}

#[test]
fn desconfia_de_lo_desconocido() {
    let mut c = Cerebro::nuevo(None);
    let p = c.pensar("xkcd qwpz")[0];
    println!("{p:?}");
    assert_eq!(p.0, Intencion::Nada);
}
