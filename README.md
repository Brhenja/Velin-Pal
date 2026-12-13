# Velin Pal

Asistente de escritorio para terminal, en español rioplatense. Escrito en Rust,
sin crates externos y sin conexión, para una PC modesta sin AVX.

## Qué hace

- Abre aplicaciones y carpetas.
- Busca archivos y carpetas por nombre en tu carpeta personal.
- Si no entiende tus palabras, una red neuronal propia intenta adivinar, te
  pregunta y aprende de la respuesta.
- Todavía no ordena ni mueve archivos. Nunca borra.

## Cómo piensa

1. Reglas (`src/orden.rs`) para los pedidos claros.
2. Red neuronal (`src/red.rs`): trozos de palabras → 24 neuronas → intención.
   Se entrena en el momento, solo cuando hace falta, con `src/ejemplos.txt` más
   lo que le enseñaste (`aprendido.txt`; podés abrirlo y corregirlo).

## Descargar y probar

En la pestaña **Actions**, abrí la última ejecución de «Compilar» y bajá el
archivo de tu sistema. En antiX, además del zip hay que extraer el `.tar.gz`:

    unzip velin-pal-linux-x86_64.zip
    tar -xzf velin-pal-linux-x86_64.tar.gz
    ./velin-pal

Cosas para probar:

    pensa tengo el escritorio hecho un lio
    quiero dibujar algo en el paint
    abrime el navegador

## Novedades v0.5.0

- **Ordenar con vista previa y deshacer**: agrupa los archivos sueltos de una carpeta en `Ordenado/<categoría>`, muestra qué haría, pide confirmación, nunca pisa ni borra, registra cada movimiento antes de hacerlo y `deshacer` lo revierte.
- **Búsqueda más rápida**: comando `indexar` arma un índice de texto; las búsquedas lo usan.
- **Abrir lo encontrado**: «abrí el primero», «abrilo». No ejecuta programas ni scripts desde resultados.
- **Charla**: saludos, hora, fecha, chistes, calculadora, recuerda tu nombre. Red de 32 neuronas con 16 intenciones, y comandos `aprendido`, `olvidar`, `corregir`.

## Novedades v0.6.0: modelo propio

- **Modelo entrenado afuera**: vectores de palabras y de pedacitos de palabras (estilo fastText) + capa oculta de 64 neuronas, 18 intenciones. Pesos en `src/modelo.bin` (1,4 MB, enteros de 8 bits). Sin AVX ni dependencias. Se reentrena con `tools/corpus.py` + `cargo run --release --bin entrenar -- corpus.txt src/ejemplos.txt tools/prueba.txt src/modelo.bin`.
- **Tus correcciones mandan**: lo que enseñás con `corregir` se compara por parecido y gana sobre el modelo, sin reentrenar.
- **Corrector de tipeo** para palabras conocidas, **contexto** («y el escritorio?», «de nuevo»), calculadora con raíz, potencias y porcentajes, respuestas a lo que no puede hacer (clima, noticias, mensajes).
- `tools/prueba.txt`: 204 frases escritas a mano para medir el acierto real.

## Novedades v0.7.0: Wikipedia y modelo de lenguaje (opcionales)

Dos archivos aparte, que se bajan una vez desde **Releases** y se ponen en la carpeta de datos (el comando `info` la muestra) o al lado del `.exe`:

- `wikipedia.bin` (≈110 MB, 200 mil artículos de la Wikipedia en español, introducciones; CC BY-SA 4.0). Preguntas como «qué es una red neuronal» o «quién fue San Martín». Lo arma `tools/wiki_construir.py` en el CI.
- `lenguaje.bin` (≈500 MB, Qwen2.5-0.5B-Instruct, Apache 2.0, en enteros de 8 bits). Motor propio en `src/lenguaje.rs` (tokenizador, transformer, SSSE3 si hay). Redacta la respuesta con el texto de Wikipedia, y charla cuando no hay un pedido (`ia <frase>` fuerza la charla). Verificado en el CI contra transformers: mismos tokens y mismo texto.

Sin esos archivos todo sigue funcionando como antes. El modelo solo genera texto: no ejecuta nada.
Además: `olvidar N`, «1 paint» al enseñar, «quiero escribir» abre el bloc de notas.

## v0.7.2

- Las preguntas factuales («qué/por qué/cómo…») se prueban primero con Wikipedia; solo se usa el artículo si su puntaje pasa de 40 (medido sobre datos reales: buenos ≥ 47, basura ≤ 32). Si no, contesta la charla.
- Más fórmulas de tema: «por qué ocurre…», «cómo funciona…», «para qué sirve…».
- El modelo calcula solo los tokens de texto válido en español (menos cuentas por token; ganancia estimada ~20 %, sin medir).
- Límite conocido: el modelo de 0.5B puede inventar o darle la razón a una afirmación falsa.

## v0.8.0

**Velocidad** (cada punto medido en un servidor, no en un Celeron; las comparaciones son del mismo equipo)
- El modelo procesa el texto de entrada en bloques de 32 tokens (lee los pesos una vez por bloque).
- Hilos que se crean una sola vez, en vez de uno por cuenta.
- El archivo del modelo se mapea en memoria (`VELIN_SIN_MMAP=1` lo desactiva).
- El estado del texto fijo del comienzo se guarda en `cache/prefijo.kv` y se carga en la próxima corrida.
- Contexto de Wikipedia más corto (320 caracteres).
- Opción de 4 bits (`lenguaje-q4.bin`, 364 MB en vez de 499 MB; `VELIN_Q4=1` para preferirlo). En el servidor no fue más rápida y una respuesta salió peor, por eso no es la predeterminada. Falta probarla en el Celeron.

**Inteligencia**
- Wikipedia primero para preguntas de hechos; si el artículo se llama justo como lo pedido, se responde con su texto (sin modelo, sin inventar).
- Los seguimientos («¿y cuánto mide?») se responden con el texto del artículo a la vista.
- Lo que afirmás con años o cifras se contrasta con el artículo: coincide, no coincide, o «no lo puedo confirmar» (no se da por cierto).
- Reglas de identidad («¿sos un humano?»).
- Grafo de hechos tuyos (`hechos.txt`): «mi hermano se llama Juan», «vivo en Rosario», «¿cómo se llama mi hermano?», «¿qué sabés de mí?».
- Planes de varios pasos: «abrí descargas y después escritorio». Solo se arman si cada pedazo es una orden conocida.
- `velin-pal sintonizar wikipedia.bin tools/pruebas_wiki.txt`: búsqueda evolutiva de los pesos del ranking. Con 40 preguntas subió el entrenamiento de 0.81 a 0.90 y la validación quedó igual en 0.90, así que no se adoptaron los pesos nuevos.
- El resumen de los artículos ya no empieza con avisos de redirección (requiere regenerar `wikipedia.bin`).

## v0.8.1

- «¿Y vos sos un humano?» y preguntas compuestas («¿qué es un humano? ¿vos sos uno?») ahora llegan a las reglas de identidad; «¿seguro?» confirma lo último que dije sobre mí en vez de contestar «¡Claro!».
- Los teclazos («raidhiahihis…») se detectan (el tokenizador los parte en muchísimos pedacitos) y se contesta «No te entendí».
- El modelo responde siempre en español (antes se pasaba al inglés con texto raro).

## v0.9.0 — enfoque: acciones sobre la compu

Velin Pal pasa a ser, ante todo, un asistente para manejar la computadora. El modelo de lenguaje queda recortado: por defecto **no charla** (`modo charla` lo vuelve a activar, o `VELIN_CHARLA=1`).

Acciones nuevas (reglas, sin modelo; todas con la carpeta actual de la sesión):
- `andá a descargas`, `entrá a la carpeta Fotos`, `subí un nivel`, `andá a C:\Users\...`, `dónde estoy`
- `qué hay acá`, `qué hay en descargas`
- `cuánto pesa esta carpeta`, `cuánto pesa informe.pdf` (suma recursiva, sin seguir enlaces, con tope de tiempo)
- `creá una carpeta Fotos`, `creá un archivo notas.txt con el texto hola` (siempre pregunta antes; nunca pisa algo que existe; no crea en carpetas del sistema; verifica que quedó bien)
- `abrí notas.txt` (si está en la carpeta actual; programas y scripts no se ejecutan desde acá)
- Comandos de una **lista cerrada** de solo lectura, sin shell y con tope de 10 s: `mi ip`, `espacio libre`, `ram libre`, `procesos`, `versión del sistema`, `quién soy`, `ping a <sitio>` (el sitio se valida). «Ejecutá <cualquier cosa>» no ejecuta nada: es una regla de seguridad.
- Cada creación, cada comando, cada `ir`, `pesar` y `abrir` queda en `registro.log` (una línea por operación, con resultado).

El modelo de lenguaje ahora se usa para una sola cosa específica: cuando las reglas no entienden un pedido, **elige una letra** de una lista de acciones (sin generar texto), el código arma la frase, la valida con las reglas y pregunta «¿Quisiste decir …? (s/n)» antes de hacer nada.
