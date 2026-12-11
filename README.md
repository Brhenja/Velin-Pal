# Velin Pal

Asistente de escritorio para terminal, en español rioplatense. Escrito en Rust,
sin crates externos y sin conexión.

Estado: **etapa 0**. Todavía no abre, busca ni ordena nada: solo mide su consumo.

## Descargar

En la pestaña **Actions**, abrí la última ejecución de «Compilar» y bajá el
archivo de tu sistema, al final de la página.

## Probar

antiX (en la carpeta donde descargaste):

    unzip velin-pal-linux-x86_64.zip
    tar -xzf velin-pal-linux-x86_64.tar.gz
    ./velin-pal info
    ./velin-pal

Windows 10 (PowerShell, después de extraer el zip):

    .\velin-pal.exe info
    .\velin-pal.exe

Dentro del programa, escribí `medir`, esperá un minuto y volvé a escribir
`medir`: la «CPU usada» casi no tiene que cambiar.
