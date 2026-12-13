#!/usr/bin/env python3
"""Crea un modelo de juguete con pesos al azar (`lm_mini.bin`) y la respuesta
esperada de una implementación de referencia en numpy (`lm_mini.json`), para
probar el motor de src/lenguaje.rs sin bajar nada. Uso: lm_mini.py carpeta"""
import math
import sys

import numpy as np
import regex

from lm_formato import Escritor, byte_a_unicode, cuantizar, cuantizar_q4, desquantizar

PATRON = (r"(?i:'s|'t|'re|'ve|'m|'ll|'d)|[^\r\n\p{L}\p{N}]?\p{L}+|\p{N}| ?[^\s\p{L}\p{N}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+")

CFG = dict(vocab=300, hidden=32, inter=64, capas=2, cabezas=4, cabezas_kv=2, largo_cabeza=8, atado=1,
           max_pos=512, rope_theta=10000.0, eps=1e-6)


def tokenizador():
    """256 bytes + algunas uniones + 3 especiales. Devuelve (tokens, merges, mapa)."""
    b2u = byte_a_unicode()
    vocab = {b2u[b]: b for b in range(256)}
    tokens = [bytes([b]) for b in range(256)]
    textos = [b2u[b] for b in range(256)]
    merges = []
    for a, b in [("e", "s"), ("l", "a"), ("o", "s"), ("c", "i"), ("es", " "), ("a", "r"), ("ar", "e"), ("d", "e"),
                 ("Ġ", "d"), ("Ġd", "e"), ("t", "h"), ("th", "e"), ("Ã", "³"), ("Ã", "¡")]:
        sa, sb = a, b
        if sa not in vocab or sb not in vocab:
            continue
        nuevo = sa + sb
        vocab[nuevo] = len(tokens)
        inv = {v: k for k, v in b2u.items()}
        tokens.append(bytes(inv[c] for c in nuevo))
        textos.append(nuevo)
        merges.append((vocab[sa], vocab[sb], vocab[nuevo]))
    especiales = {}
    for nombre in ("<|im_start|>", "<|im_end|>", "<|endoftext|>"):
        especiales[nombre] = len(tokens)
        tokens.append(nombre.encode())
        textos.append(nombre)
    return tokens, merges, vocab, especiales, b2u


def codificar(texto, vocab, merges, b2u):
    rangos = {(a, b): (i, r) for i, (a, b, r) in enumerate(merges)}
    ids = []
    for pre in regex.findall(PATRON, texto):
        partes = [vocab[b2u[b]] for b in pre.encode("utf-8")]
        while len(partes) > 1:
            mejor = None
            for i in range(len(partes) - 1):
                x = rangos.get((partes[i], partes[i + 1]))
                if x and (mejor is None or x[0] < mejor[0]):
                    mejor = (x[0], i, x[1])
            if mejor is None:
                break
            _, i, r = mejor
            partes[i:i + 2] = [r]
        ids += partes
    return ids


def silu(x):
    return x / (1.0 + np.exp(-x))


def rms(x, w, eps):
    return x / math.sqrt(float(np.mean(x * x)) + eps) * w


def adelante(P, cfg, ids):
    """Referencia: devuelve los logits después de cada token."""
    hd, nh, nkv = cfg["largo_cabeza"], cfg["cabezas"], cfg["cabezas_kv"]
    caches = [([], []) for _ in range(cfg["capas"])]
    salida = []
    for pos, tok in enumerate(ids):
        x = P["embed"][tok].copy()
        for l, L in enumerate(P["capas"]):
            h = rms(x, L["na"], cfg["eps"])
            q = (L["wq"] @ h + L["bq"]).reshape(nh, hd)
            k = (L["wk"] @ h + L["bk"]).reshape(nkv, hd)
            v = (L["wv"] @ h + L["bv"]).reshape(nkv, hd)
            inv = cfg["rope_theta"] ** (-np.arange(0, hd, 2) / hd)
            ang = pos * inv
            c, s = np.cos(ang), np.sin(ang)

            def rot(t):
                a, b = t[:, : hd // 2], t[:, hd // 2:]
                return np.concatenate([a * c - b * s, b * c + a * s], axis=1)

            q, k = rot(q), rot(k)
            caches[l][0].append(k)
            caches[l][1].append(v)
            K = np.stack(caches[l][0])  # (t, nkv, hd)
            V = np.stack(caches[l][1])
            o = np.zeros((nh, hd))
            for hh in range(nh):
                g = hh // (nh // nkv)
                sc = K[:, g, :] @ q[hh] / math.sqrt(hd)
                sc = np.exp(sc - sc.max())
                sc /= sc.sum()
                o[hh] = sc @ V[:, g, :]
            x = x + L["wo"] @ o.reshape(-1)
            h = rms(x, L["nf"], cfg["eps"])
            x = x + L["down"] @ (silu(L["gate"] @ h) * (L["up"] @ h))
        salida.append(P["embed"] @ rms(x, P["nfinal"], cfg["eps"]))
    return salida


def main():
    carpeta = sys.argv[1]
    rng = np.random.default_rng(7)
    cfg = dict(CFG)
    tokens, merges, vocab, esp, b2u = tokenizador()
    cfg["vocab"] = len(tokens) + 5  # filas de sobra, como en los modelos reales
    cfg.update(id_im_start=esp["<|im_start|>"], id_im_end=esp["<|im_end|>"], id_fin=esp["<|endoftext|>"])
    H, I, nh, nkv, hd = cfg["hidden"], cfg["inter"], cfg["cabezas"], cfg["cabezas_kv"], cfg["largo_cabeza"]

    def mat(f, c, esc=0.3):
        F = rng.normal(0, esc, (f, c))
        e, q = cuantizar(F)
        ops.append(("m", F))
        return e, q

    ops = []  # lo escrito, para repetirlo en 4 bits
    w = Escritor(carpeta + "/lm_mini.bin")
    w.cabecera(cfg, tokens, merges, [vocab[b2u[b]] for b in range(256)])
    P = {"capas": []}
    e, q = mat(cfg["vocab"], H, 0.5)
    w.matriz(e, q)
    P["embed"] = desquantizar(e, q)
    for _ in range(cfg["capas"]):
        L = {}
        L["na"] = rng.normal(1, 0.1, H).astype(np.float32)
        w.vector(L["na"])
        ops.append(("v", L["na"]))
        for nombre, f in (("q", nh * hd), ("k", nkv * hd), ("v", nkv * hd)):
            e, q = mat(f, H)
            w.matriz(e, q)
            L["w" + nombre] = desquantizar(e, q)
            L["b" + nombre] = rng.normal(0, 0.1, f).astype(np.float32)
            w.vector(L["b" + nombre])
            ops.append(("v", L["b" + nombre]))
        e, q = mat(H, nh * hd)
        w.matriz(e, q)
        L["wo"] = desquantizar(e, q)
        L["nf"] = rng.normal(1, 0.1, H).astype(np.float32)
        w.vector(L["nf"])
        ops.append(("v", L["nf"]))
        for nombre, f, c in (("gate", I, H), ("up", I, H), ("down", H, I)):
            e, q = mat(f, c)
            w.matriz(e, q)
            L[nombre] = desquantizar(e, q)
        P["capas"].append(L)
    P["nfinal"] = rng.normal(1, 0.1, H).astype(np.float32)
    w.vector(P["nfinal"])
    ops.append(("v", P["nfinal"]))
    w.cerrar()

    # El mismo modelo con las capas en 4 bits (VPL2).
    w4 = Escritor(carpeta + "/lm_mini_q4.bin")
    w4.cabecera(cfg, tokens, merges, [vocab[b2u[b]] for b in range(256)], magia=b"VPL2")
    primero = True
    for tipo, x in ops:
        if tipo == "v":
            w4.vector(x)
        elif primero:
            w4.matriz(*cuantizar(x))
            primero = False
        else:
            w4.matriz4(*cuantizar_q4(x))
    w4.cerrar()

    textos = ["hola, ¿cómo estás? Hay 12 días.", "La capital de España es Madrid.\n\nOtra línea  con  espacios ", "it's the 3rd áéíóú ñ 😀 x=5;"]
    codif = [codificar(t, vocab, merges, b2u) for t in textos]
    ids = codif[0][:6] + [esp["<|im_start|>"]]
    logits = adelante(P, cfg, ids)
    with open(carpeta + "/lm_mini.txt", "w") as f:
        for t, c in zip(textos, codif):
            f.write("texto|" + t.encode("utf-8").hex() + "|" + ",".join(map(str, c)) + "\n")
        f.write("ids|" + ",".join(map(str, ids)) + "\n")
        f.write("argmax|" + ",".join(str(int(np.argmax(l))) for l in logits) + "\n")
        f.write("logits|" + ",".join(repr(float(v)) for v in logits[-1]) + "\n")
    print("listo:", len(codif[0]), "tokens en el primer texto")


if __name__ == "__main__":
    main()
