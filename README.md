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
