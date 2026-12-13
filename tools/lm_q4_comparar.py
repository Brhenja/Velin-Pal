#!/usr/bin/env python3
"""Compara lenguaje.bin (8 bits) con lenguaje-q4.bin (4 bits): mismas preguntas, sin
azar, y mide cuánto coinciden y cuánto tarda cada uno. Solo informa: no falla.
Uso: lm_q4_comparar.py velin-pal lenguaje.bin lenguaje-q4.bin"""
import subprocess
import sys
import time

exe, q8, q4 = sys.argv[1:4]
SISTEMA = "Sos Velin Pal, un asistente de escritorio. Hablás en español rioplatense, de forma amable y breve."
PREGUNTAS = [
    "Hola, ¿cómo andás?",
    "¿Cuál es la capital de Francia?",
    "Contame en dos oraciones qué es una computadora.",
    "¿Quién escribió el Quijote?",
    "Dame un consejo para estudiar mejor.",
    "¿Por qué el cielo es azul?",
]


def correr(bin_, pregunta):
    t = time.time()
    r = subprocess.run([exe, "lm-voraz", bin_, SISTEMA, pregunta, "60"], capture_output=True, text=True, timeout=900)
    return r.stdout.strip(), time.time() - t


def prefijo(a, b):
    n = 0
    for x, y in zip(a, b):
        if x != y:
            break
        n += 1
    return n


iguales, t8, t4, pref = 0, 0.0, 0.0, 0
for p in PREGUNTAS:
    a, ta = correr(q8, p)
    b, tb = correr(q4, p)
    t8 += ta
    t4 += tb
    pref += prefijo(a, b) / max(1, len(a))
    iguales += a == b
    print(f"\n» {p}\n  8 bits ({ta:.1f} s): {a}\n  4 bits ({tb:.1f} s): {b}")
n = len(PREGUNTAS)
print(f"\nRespuestas idénticas: {iguales}/{n}. Coincidencia media del comienzo: {100 * pref / n:.0f} %.")
print(f"Tiempo total (incluye cargar el archivo): 8 bits {t8:.1f} s, 4 bits {t4:.1f} s.")
