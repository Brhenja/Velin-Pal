#!/usr/bin/env python3
"""Compara el motor de Velin Pal con Hugging Face transformers (la respuesta
de referencia) sobre el modelo real. Corre en el CI.
Uso: lm_comparar.py carpeta_del_modelo ruta_a_velin-pal lenguaje.bin"""
import subprocess
import sys

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

carpeta, binario, lenguaje = sys.argv[1:4]
tok = AutoTokenizer.from_pretrained(carpeta)
modelo = AutoModelForCausalLM.from_pretrained(carpeta, torch_dtype=torch.float32)
modelo.eval()

frases = [
    "La capital de Francia es",
    "Hola, ¿cómo estás? Hoy hay 12 grados.\n\nUna línea nueva con  espacios y 'comillas'.",
    "El perro corre por el parque y la niña juega con la pelota ñandú áéíóú",
]
mal = 0
for f in frases:
    ref = tok(f, return_tensors="pt").input_ids
    salida = subprocess.run([binario, "lm-ids", lenguaje, f], capture_output=True, text=True, check=True).stdout.strip()
    nuestros = [int(x) for x in salida.split(",")]
    if nuestros != ref[0].tolist():
        mal += 1
        print("TOKENIZADOR DISTINTO:", repr(f), "\n  hf:", ref[0].tolist(), "\n  vp:", nuestros)
    else:
        print("tokenizador igual:", repr(f), len(nuestros), "tokens")

# Texto generado (voraz) de las dos implementaciones.
chat = [{"role": "system", "content": "Sos un asistente que responde en español, breve."},
        {"role": "user", "content": "¿Cuál es la capital de Francia?"}]
ids = tok.apply_chat_template(chat, add_generation_prompt=True, return_tensors="pt", return_dict=True)
with torch.no_grad():
    out = modelo.generate(**ids, max_new_tokens=24, do_sample=False, repetition_penalty=1.0)
ref_texto = tok.decode(out[0][ids["input_ids"].shape[1]:], skip_special_tokens=True)
print("referencia:", repr(ref_texto))
nuestro = subprocess.run([binario, "lm-voraz", lenguaje, "Sos un asistente que responde en español, breve.",
                          "¿Cuál es la capital de Francia?", "24"], capture_output=True, text=True, check=True).stdout
print("velin-pal :", repr(nuestro))
n = min(len(ref_texto), len(nuestro), 40)
if ref_texto[:n] != nuestro[:n]:
    mal += 1
    print("EL TEXTO GENERADO DIFIERE")
sys.exit(1 if mal else 0)
