"""Formato `lenguaje.bin` de Velin Pal (VPL1) y su escritor. Lo usan
lm_convertir.py (modelo real, en el CI) y lm_mini.py (modelo de prueba).

Todo little-endian:
  "VPL1"
  14 × u32: vocab, hidden, inter, capas, cabezas, cabezas_kv, largo_cabeza,
            atado (1 = la salida comparte la matriz de entrada), max_pos,
            n_tokens, n_merges, id_im_start, id_im_end, id_fin
  2 × f32: rope_theta, eps
  n_tokens × (u16 largo, bytes)           bytes crudos de cada token
  n_merges × (u32 a, u32 b, u32 resultado) por orden de prioridad
  256 × u32: id del token de cada byte
  tensores. Una matriz M se guarda como [rows × f32 escalas][rows*cols × i8].
    embed M(vocab, hidden)
    por capa: norm_atencion f32[hidden], wq M, bq f32, wk M, bk f32, wv M, bv f32,
              wo M, norm_ffn f32[hidden], gate M, up M, down M
    norm_final f32[hidden]
    si no está atado: salida M(vocab, hidden)
"""
import struct

import numpy as np


def cuantizar(w):
    """Por fila, simétrico a 8 bits. Devuelve (escalas f32, datos i8)."""
    w = np.asarray(w, dtype=np.float32)
    maximo = np.abs(w).max(axis=1)
    escalas = np.where(maximo > 0, maximo / 127.0, 1.0).astype(np.float32)
    q = np.clip(np.rint(w / escalas[:, None]), -127, 127).astype(np.int8)
    return escalas, q


def desquantizar(escalas, q):
    return q.astype(np.float32) * escalas[:, None]


class Escritor:
    def __init__(self, ruta):
        self.f = open(ruta, "wb")

    def cabecera(self, cfg, tokens, merges, byte_a_id):
        f = self.f
        f.write(b"VPL1")
        f.write(struct.pack("<14I", cfg["vocab"], cfg["hidden"], cfg["inter"], cfg["capas"], cfg["cabezas"],
                            cfg["cabezas_kv"], cfg["largo_cabeza"], cfg["atado"], cfg["max_pos"], len(tokens),
                            len(merges), cfg["id_im_start"], cfg["id_im_end"], cfg["id_fin"]))
        f.write(struct.pack("<2f", cfg["rope_theta"], cfg["eps"]))
        for t in tokens:
            f.write(struct.pack("<H", len(t)) + t)
        for a, b, r in merges:
            f.write(struct.pack("<3I", a, b, r))
        f.write(struct.pack("<256I", *byte_a_id))

    def vector(self, v):
        self.f.write(np.asarray(v, dtype="<f4").tobytes())

    def matriz(self, escalas, q):
        self.f.write(np.asarray(escalas, dtype="<f4").tobytes())
        self.f.write(np.ascontiguousarray(q, dtype=np.int8).tobytes())

    def cerrar(self):
        self.f.close()


def byte_a_unicode():
    """La tabla de GPT-2: cada byte tiene un carácter visible."""
    bs = list(range(ord("!"), ord("~") + 1)) + list(range(ord("¡"), ord("¬") + 1)) + list(range(ord("®"), ord("ÿ") + 1))
    cs = bs[:]
    n = 0
    for b in range(256):
        if b not in bs:
            bs.append(b)
            cs.append(256 + n)
            n += 1
    return {b: chr(c) for b, c in zip(bs, cs)}
