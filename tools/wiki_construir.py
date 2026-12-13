#!/usr/bin/env python3
"""Arma `wikipedia.bin` para Velin Pal (herramienta de desarrollo; corre en el CI).

Entrada: parquet de «wikimedia/wikipedia» (columnas title, text) o un .jsonl
con {"title":..., "text":...} (para pruebas).
Se queda con los N artículos más largos (el largo es un indicador de
importancia) y guarda título + introducción + un índice de palabras.

Formato (todo little-endian), leído por src/wikipedia.rs:
  cabecera de 64 bytes: "VPW1", n_docs u32, n_terminos u32, n_titulos u32,
      reservado u32, y cinco u64: desplazamientos de docs_idx, docs,
      terminos, postings, titulos.
  docs_idx : n_docs × u32  (desplazamiento de cada documento dentro de docs)
  docs     : [importancia u8][largo_titulo u8][titulo][largo_intro u16][intro]
  terminos : n_terminos × (hash u32, desplazamiento u32, cantidad u32),
             ordenado por hash; desplazamiento en entradas de u32 de postings
  postings : u32 = (documento << 1) | aparece_en_el_titulo
  titulos  : n_titulos × (hash u64, documento u32) ordenado
Los documentos van ordenados de más a menos importante.
"""
import argparse
import glob
import heapq
import json
import math
import re
import struct
import sys
import unicodedata

MARCAS_DESAMBIGUACION = ("puede referirse a", "hace referencia a varios", "puede hacer referencia a", "suele referirse a",
                         "se refiere a:", "pueden referirse a", "es el nombre de varios", "puede designar")

PARADAS = set("""a al algo algunas algunos ante antes aquel aquella aqui asi aun aunque bajo cada como con contra cual
cuales cuando de del desde donde dos e el ella ellas ellos en entre era eran es esa esas ese eso esos esta estaba estan
este esto estos fue fueron ha han hasta hay la las le les lo los mas me mi mis mucho muy ni no nos o otra otras otro otros
para pero por porque que se sea segun ser si sin sobre su sus tambien tan tanto te tiene tienen todo tras tu tus un una
uno unos y ya the of and""".split())


AVISOS = ("redirig", "véase", "Para otras acepciones", "Para otros usos", "desambiguación")


def plano(texto):
    """Minúsculas y sin acentos (la ñ se conserva)."""
    t = texto.lower().replace("ñ", "\x00")
    t = unicodedata.normalize("NFD", t)
    t = "".join(c for c in t if unicodedata.category(c) != "Mn")
    return t.replace("\x00", "ñ")


def palabras(texto):
    return re.findall(r"[a-z0-9ñ]+", plano(texto))



def raiz(w):
    """Quita la s o es final para que «dinosaurios» encuentre «dinosaurio»."""
    # «redes» -> «red», pero «borges» -> «borge».
    if len(w) > 4 and w.endswith("es") and w[-3] in "lrndzs":
        return w[:-2]
    if len(w) > 3 and w.endswith("s"):
        return w[:-1]
    return w


def limpiar(t):
    """Saca restos de marcas de wikitexto que quedan en el texto."""
    for _ in range(4):
        t = re.sub(r"\{\{[^{}]*\}\}", "", t)
    t = re.sub(r"\[\[(?:[^\]|]*\|)?([^\]]*)\]\]", r"\1", t)
    t = re.sub(r"<[^>]+>", "", t)
    t = t.replace("'" * 3, "").replace("'" * 2, "").replace("&nbsp;", " ")
    t = re.sub(r"\(\s*[,;:\s]*\)", "", t)
    t = re.sub(r"\(([^()]*?),\s*\)", r"(\1)", t)
    t = re.sub(r"\s+", " ", t).strip()
    return re.sub(r"\s+([,.;:])", r"\1", t)


def fnv32(s):
    h = 0x811C9DC5
    for b in s.encode("utf-8"):
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return h


def fnv64(s):
    h = 0xCBF29CE484222325
    for b in s.encode("utf-8"):
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def clave_titulo(titulo):
    return " ".join(palabras(titulo))


def introduccion(texto, maximo=600):
    partes = []
    for p in texto.split("\n"):
        p = limpiar(p)
        # Restos de plantillas, listas y títulos no son una introducción.
        if len(p) < 40 or "{{" in p or "}}" in p or p[0] in "|=*#:;!":
            continue
        # Avisos del comienzo («X redirige aquí. Para otras acepciones, véase…»).
        if len(p) < 300 and any(m in p for m in AVISOS):
            continue
        partes.append(p)
    if not partes:
        return ""
    intro = partes[0]
    i = 1
    while len(intro) < 120 and i < len(partes) and len(intro) + len(partes[i]) < maximo:
        intro += " " + partes[i]
        i += 1
    if len(intro) > maximo:
        corte = intro[:maximo]
        punto = max(corte.rfind(". "), corte.rfind(".) "))
        intro = corte[: punto + 1] if punto > maximo // 3 else corte.rsplit(" ", 1)[0] + "…"
    return intro


def leer_articulos(origen):
    if origen.endswith(".jsonl"):
        with open(origen, encoding="utf-8") as f:
            for linea in f:
                d = json.loads(linea)
                yield d["title"], d["text"]
        return
    import pyarrow.parquet as pq

    for ruta in sorted(glob.glob(origen + "/**/*.parquet", recursive=True)):
        pf = pq.ParquetFile(ruta)
        for lote in pf.iter_batches(batch_size=2000, columns=["title", "text"]):
            for t, x in zip(lote.column("title").to_pylist(), lote.column("text").to_pylist()):
                yield t, x


def construir(origen, salida, maximo, minimo=400):
    montón = []  # (largo, n, titulo, intro)
    n = 0
    for titulo, texto in leer_articulos(origen):
        n += 1
        if not texto or len(texto) < minimo or len(titulo) > 120:
            continue
        # Páginas de desambiguación y listas: no sirven para responder.
        if titulo.lower().startswith(("lista de", "anexo:")) or any(m in texto[:300] for m in MARCAS_DESAMBIGUACION):
            continue
        item = (len(texto), n, titulo, texto)
        if len(montón) < maximo:
            heapq.heappush(montón, item)
        elif item > montón[0]:
            heapq.heapreplace(montón, item)
    print(f"{n} artículos leídos, {len(montón)} elegidos", file=sys.stderr)

    docs = []
    for largo, _, titulo, texto in sorted(montón, reverse=True):
        intro = introduccion(texto)
        if len(intro) < 40:
            continue
        docs.append((largo, titulo, intro))
    cantidad = len(docs)

    # Importancia 0..255 según la posición (0 = la más importante).
    bloque_docs = bytearray()
    desplazamientos = []
    posting = {}
    titulos = []
    for i, (largo, titulo, intro) in enumerate(docs):
        imp = 255 - min(255, int(255 * i / max(1, cantidad)))
        t = titulo.encode("utf-8")[:200]
        while True:
            try:
                t.decode("utf-8")
                break
            except UnicodeDecodeError:
                t = t[:-1]
        e = intro.encode("utf-8")[:1000]
        while True:
            try:
                e.decode("utf-8")
                break
            except UnicodeDecodeError:
                e = e[:-1]
        desplazamientos.append(len(bloque_docs))
        bloque_docs += struct.pack("<BB", imp, len(t)) + t + struct.pack("<H", len(e)) + e

        en_titulo = {raiz(w) for w in palabras(titulo) if w not in PARADAS}
        en_intro = {raiz(w) for w in palabras(intro) if w not in PARADAS}
        for w in en_titulo | en_intro:
            posting.setdefault(fnv32(w), []).append((i << 1) | (1 if w in en_titulo else 0))
        clave = clave_titulo(titulo)
        titulos.append((fnv64(clave), i))
        base = clave_titulo(re.sub(r"\s*\(.*?\)", "", titulo))
        if base and base != clave:
            # Con «~» delante: coincide con el título sin el paréntesis.
            titulos.append((fnv64("~" + base), i))
    titulos.sort()

    # Los términos que aparecen en casi todo no aportan: se descartan.
    limite = max(50, cantidad // 4)
    terminos = []
    bloque_post = bytearray()
    cuenta_post = 0
    for h in sorted(posting):
        lista = posting[h]
        if len(lista) > limite:
            continue
        terminos.append((h, cuenta_post, len(lista)))
        bloque_post += struct.pack(f"<{len(lista)}I", *lista)
        cuenta_post += len(lista)

    idx = struct.pack(f"<{cantidad}I", *desplazamientos)
    bloque_terminos = b"".join(struct.pack("<III", *t) for t in terminos)
    bloque_titulos = b"".join(struct.pack("<QI", *t) for t in titulos)

    cab = 64
    o_idx = cab
    o_docs = o_idx + len(idx)
    o_terminos = o_docs + len(bloque_docs)
    o_post = o_terminos + len(bloque_terminos)
    o_titulos = o_post + len(bloque_post)
    cabecera = b"VPW1" + struct.pack("<IIII", cantidad, len(terminos), len(titulos), 0)
    cabecera += struct.pack("<5Q", o_idx, o_docs, o_terminos, o_post, o_titulos)
    cabecera = cabecera.ljust(cab, b"\0")
    with open(salida, "wb") as f:
        for parte in (cabecera, idx, bloque_docs, bloque_terminos, bloque_post, bloque_titulos):
            f.write(parte)
    total = o_titulos + len(bloque_titulos)
    print(f"{cantidad} documentos, {len(terminos)} términos, {total / 1e6:.1f} MB", file=sys.stderr)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("origen", help="carpeta con parquet, o un .jsonl")
    ap.add_argument("salida")
    ap.add_argument("--max", type=int, default=200000)
    ap.add_argument("--min", type=int, default=400, help="largo mínimo del artículo")
    a = ap.parse_args()
    construir(a.origen, a.salida, a.max, a.min)
