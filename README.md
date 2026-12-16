# Velin Pal

Asistente de escritorio para terminal, en español rioplatense. Rust sin crates
externos, pensado para una PC modesta (Celeron N2808, 4 GB, sin AVX, sin GPU).
Arranca al instante: no carga modelos de lenguaje ni enciclopedias.

## Qué hace (v1.0)

- **Carpetas y archivos:** «andá a descargas», «subí un nivel», «qué hay acá»,
  «cuánto pesa esta carpeta», «creá una carpeta Fotos», «creá un archivo
  notas.txt con el texto hola», «ordená el escritorio» (con vista previa y «deshacé»).
- **Programas:** «abrí paint». Si no lo conoce, lo busca y pregunta antes de guardarlo.
- **Sistema (lista cerrada, solo lectura):** «mi ip», «espacio libre», «ram libre»,
  «procesos», «versión del sistema», «cómo se llama mi compu», «ping a google.com».
- **Día a día:** «anotá comprar pan» / «mis notas», «temporizador de 10 minutos»,
  «recordame en media hora de sacar la pizza», «generame una contraseña de 20»,
  «abrí youtube», «buscá recetas en google», «10 km en millas», «cuánto es 12 por 7».
- **Seguimiento:** «abrila», «cuánto pesa eso», «entrá ahí», «qué hay adentro» se refieren a la última carpeta o archivo.
- **Notas:** «anotá…», «mis notas», «notas pendientes», «buscá en mis notas pan», «marcá la nota 2 como hecha» (nada se borra).
- **Registro del chat:** cada conversación queda en `chat/chatN.log` (carpeta de datos). Contraseñas y claves no se registran.
- **`reporte`:** muestra las frases que no entendió, para enseñarle.
- **Si falta un dato, lo pregunta** («ordená» → «¿qué carpeta querés ordenar?»).
- **IA opcional con FreeLLMAPI:** `ia <pregunta>` pregunta directo; las preguntas generales
  sueltas piden confirmación antes de salir. «Haceme un proyecto de…» crea una carpeta nueva
  en `Proyectos` dentro de tu carpeta de usuario. Escribí `api` y seguí los pasos.
- **Segundo plano (Windows):** «segundo plano» oculta la ventana (RAM mínima, sin CPU);
  Ctrl+Alt+V la trae de vuelta, y los avisos también.

## Seguridad (reglas fijas)

- Nunca ejecuta texto como comando: todo sale de una lista cerrada con parámetros validados.
- Nunca borra ni pisa archivos (`create_new`); mover/crear pide confirmación.
- No toca carpetas del sistema ni pide permisos de administrador.
- Cada operación queda en `registro.log` (carpeta de datos; `info` dice dónde).
- Notas: solo se agregan. Contraseñas: aleatorio del sistema, no se guardan.
- Webs: solo http/https armadas por el programa.
- API: solo HTTP a `localhost` o red local (sin HTTPS no se acepta otra cosa, para que la
  clave no viaje por internet). Solo se envía el texto de tu pregunta, nunca archivos.
  Los proyectos generados se muestran y se confirman antes de crearlos, en una carpeta
  nueva, sin ejecutables ni rutas fuera de ella, y **nunca se ejecutan**.
  FreeLLMAPI reparte las consultas entre servicios gratuitos de terceros y su autor lo
  declara «para experimentación personal»: no le pidas nada privado.

## Cómo entiende

1. Reglas (`acciones.rs`, `diario.rs`, `orden.rs`, `calculo.rs`...).
2. Corrector de tipeos.
3. Red neuronal propia (`modelo.rs`, 31 intenciones, ~1,4 MB dentro del .exe) entrenada
   offline con `tools/corpus.py` + `src/ejemplos.txt`
   (`cargo run --release --bin entrenar -- corpus.txt src/ejemplos.txt tools/prueba.txt src/modelo.bin`).
   Aprende además de tus correcciones (`aprendido.txt`).

**Medido:** 59+ tests; sobre 336 frases escritas a mano por el autor del proyecto
(no es un test independiente) acierta ~98 %. **No medido:** el tiempo de respuesta en el
Celeron (la red es chica y no usa AVX, pero no hay cifras de esa máquina todavía).
En la v1.0 se quitaron el modelo de lenguaje y Wikipedia: eran lentos en esa PC.

## Descargar

En **Actions**, última ejecución de «Compilar»: `velin-pal-windows-x86_64` (.exe) o
`velin-pal-linux-x86_64` (zip con un .tar.gz adentro). No hacen falta archivos de datos.

    unzip velin-pal-linux-x86_64.zip && tar -xzf velin-pal-linux-x86_64.tar.gz && ./velin-pal

Los archivos viejos `lenguaje.bin`, `wikipedia.bin` y `cache/` ya no se usan.

## Licencia

MIT.


## Novedades 1.1

- **Modo charla** (`charla` / `basta de charla`): lo que no es un pedido de la compu se manda a la API con las últimas 8 frases de contexto. Avisa antes de activarlo.
- **Menú de corrección**: `corregir` (o responder «no» a una duda) muestra 27 opciones numeradas, incluida «hablar / preguntar».
- **Copiar, mover y renombrar** archivos con confirmación; nunca pisa ni borra, y no toca archivos de sistema.
- **Lo último que descargué** y **archivos pesados** (`archivos de más de 500 mb`).
- **Recordatorios con fecha y hora** (`recordame mañana a las 9 …`), con aviso mientras Velin Pal está abierto.
- **«¿Quisiste decir…?»** para carpetas con errores de tipeo y lista numerada si hay varias parecidas.
- Letras repetidas («holaaaa») se colapsan.

## Novedades 1.2

- **Voz** (`voz configurar C:\ruta\de\voz`): usa tu sintetizador [voz](https://github.com/Brhenja/voz) para decir las respuestas en voz alta, también avisos y recordatorios. Solo ejecuta el `voz.exe` que elegiste, sin shell, con el texto limpio como único dato (números en palabras, sin rutas ni listados). `voz probar`, `voz decir <frase>`, `voz apagar`, `voz activar`. Contraseñas y portapapeles nunca se dicen.
- **Zip**: `comprimí fotos`, `descomprimí x.zip` (nombre nuevo, nunca pisa; Windows usa `tar.exe`, Linux `zip`/`unzip`).
- **Portapapeles**: `copiá la ruta`, `copiá al portapapeles hola`, `qué tengo copiado`.
- **`mostrame x.pdf en el explorador`** y **`abrí x.txt con el bloc de notas`** (lista cerrada de programas).
- **`iniciá con windows`**: se agrega a `HKCU\...\Run` (sin administrador, con confirmación) y arranca oculta con `--fondo`.
