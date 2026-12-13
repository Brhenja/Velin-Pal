"""Formato `lenguaje.bin` de Velin Pal (VPL1) y su escritor. Lo usan
lm_convertir.py (modelo real, en el CI) y lm_mini.py (modelo de prueba).

Todo little-endian:
  "VPL1" (todo en 8 bits) o "VPL2" (las matrices de las capas en 4 bits)
  14 × u32: vocab, hidden, inter, capas, cabezas, cabezas_kv, largo_cabeza,
            atado (1 = la salida comparte la matriz de entrada), max_pos,
            n_tokens, n_merges, id_im_start, id_im_end, id_fin
  2 × f32: rope_theta, eps
  n_tokens × (u16 largo, bytes)           bytes crudos de cada token
  n_merges × (u32 a, u32 b, u32 resultado) por orden de prioridad
  256 × u32: id del token de cada byte
  tensores. Una matriz M se guarda como [rows × f32 escalas][rows*cols × i8].
    embed M(vocab, hidden)
    En VPL2 las matrices de cada capa (wq … down) son M4(rows, cols):
    [rows × cols/32 × f32 escalas][rows × cols/2 × u8] (ver cuantizar_q4); embed y
    salida siguen en 8 bits.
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


def cuantizar_q4(w):
    """4 bits con una escala por cada 32 valores de cada fila (VPL2).
    Devuelve (escalas f32 [filas, cols/32], bytes u8 [filas, cols/2]): el byte j de
    cada bloque guarda el valor j abajo y el j+16 arriba, cada uno más 8."""
    w = np.asarray(w, dtype=np.float32)
    filas, cols = w.shape
    assert cols % 32 == 0, "las columnas deben ser múltiplos de 32"
    b = w.reshape(filas, cols // 32, 32)
    maximo = np.abs(b).max(axis=2)
    mejor_e = np.ones_like(maximo)
    mejor_q = np.zeros(b.shape, dtype=np.int8)
    mejor_err = np.full(maximo.shape, np.inf, dtype=np.float32)
    for f in (1.0, 0.94, 0.88, 0.82):
        e = np.where(maximo > 0, maximo / 7.0 * f, 1.0).astype(np.float32)
        q = np.clip(np.rint(b / e[..., None]), -8, 7).astype(np.int8)
        err = ((q * e[..., None] - b) ** 2).sum(axis=2)
        mejor = err < mejor_err
        mejor_err = np.where(mejor, err, mejor_err)
        mejor_e = np.where(mejor, e, mejor_e)
        mejor_q = np.where(mejor[..., None], q, mejor_q)
    u = (mejor_q + 8).astype(np.uint8)
    empaquetado = (u[..., :16] | (u[..., 16:] << 4)).astype(np.uint8)
    return mejor_e.astype(np.float32), empaquetado.reshape(filas, cols // 2)


def desquantizar_q4(escalas, empaquetado):
    filas = empaquetado.shape[0]
    b = empaquetado.reshape(filas, -1, 16)
    bajo = (b & 15).astype(np.float32) - 8
    alto = (b >> 4).astype(np.float32) - 8
    return (np.concatenate([bajo, alto], axis=2) * escalas[..., None]).reshape(filas, -1)


def desquantizar(escalas, q):
    return q.astype(np.float32) * escalas[:, None]


class Escritor:
    def __init__(self, ruta):
        self.f = open(ruta, "wb")

    def cabecera(self, cfg, tokens, merges, byte_a_id, magia=b"VPL1"):
        f = self.f
        f.write(magia)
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

    def matriz4(self, escalas, empaquetado):
        self.f.write(np.asarray(escalas, dtype="<f4").tobytes())
        self.f.write(np.ascontiguousarray(empaquetado, dtype=np.uint8).tobytes())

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
