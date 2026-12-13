#!/usr/bin/env python3
"""Convierte Qwen2.5-Instruct (safetensors de Hugging Face) al formato
`lenguaje.bin` de Velin Pal. Corre en el CI.

Uso: lm_convertir.py carpeta_del_modelo salida.bin [q4]
  con q4 las matrices de las capas van en 4 bits (VPL2): pesa casi la mitad y lee
  menos memoria por palabra, a cambio de algo de precisión.
La carpeta debe tener config.json, tokenizer.json y model.safetensors."""
import json
import os
import struct
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
from lm_formato import Escritor, byte_a_unicode, cuantizar, cuantizar_q4  # noqa: E402


class Safetensors:
    def __init__(self, ruta):
        self.f = open(ruta, "rb")
        n = struct.unpack("<Q", self.f.read(8))[0]
        self.meta = json.loads(self.f.read(n))
        self.base = 8 + n

    def tensor(self, nombre):
        m = self.meta[nombre]
        a, b = m["data_offsets"]
        self.f.seek(self.base + a)
        crudo = self.f.read(b - a)
        if m["dtype"] == "BF16":
            u = np.frombuffer(crudo, dtype=np.uint16).astype(np.uint32) << 16
            x = u.view(np.float32)
        elif m["dtype"] == "F16":
            x = np.frombuffer(crudo, dtype=np.float16).astype(np.float32)
        elif m["dtype"] == "F32":
            x = np.frombuffer(crudo, dtype=np.float32)
        else:
            raise SystemExit("tipo de dato no soportado: " + m["dtype"])
        return x.reshape(m["shape"])

    def tiene(self, nombre):
        return nombre in self.meta


def main():
    carpeta, salida = sys.argv[1], sys.argv[2]
    q4 = len(sys.argv) > 3 and sys.argv[3] == "q4"
    cfg_hf = json.load(open(carpeta + "/config.json"))
    tok = json.load(open(carpeta + "/tokenizer.json"))
    st = Safetensors(carpeta + "/model.safetensors")

    if cfg_hf.get("model_type") != "qwen2":
        raise SystemExit("solo se soporta la arquitectura qwen2, no " + str(cfg_hf.get("model_type")))
    hidden = cfg_hf["hidden_size"]
    cabezas = cfg_hf["num_attention_heads"]
    cfg = dict(
        vocab=cfg_hf["vocab_size"], hidden=hidden, inter=cfg_hf["intermediate_size"],
        capas=cfg_hf["num_hidden_layers"], cabezas=cabezas, cabezas_kv=cfg_hf["num_key_value_heads"],
        largo_cabeza=cfg_hf.get("head_dim", hidden // cabezas), atado=1 if cfg_hf.get("tie_word_embeddings") else 0,
        max_pos=cfg_hf["max_position_embeddings"], rope_theta=float(cfg_hf["rope_theta"]), eps=float(cfg_hf["rms_norm_eps"]),
    )

    # Tokenizador.
    vocab = tok["model"]["vocab"]
    inv = {v: k for k, v in byte_a_unicode().items()}
    especiales = {a["content"]: a["id"] for a in tok.get("added_tokens", [])}
    n_tokens = max(list(vocab.values()) + list(especiales.values())) + 1
    tokens = [b""] * n_tokens
    for texto, i in vocab.items():
        tokens[i] = bytes(inv[c] for c in texto)
    for texto, i in especiales.items():
        tokens[i] = texto.encode("utf-8")
    merges = []
    for m in tok["model"]["merges"]:
        a, b = m if isinstance(m, list) else m.split(" ", 1)
        if a in vocab and b in vocab and (a + b) in vocab:
            merges.append((vocab[a], vocab[b], vocab[a + b]))
    byte_id = [vocab[byte_a_unicode()[b]] for b in range(256)]
    cfg["id_im_start"] = especiales["<|im_start|>"]
    cfg["id_im_end"] = especiales["<|im_end|>"]
    cfg["id_fin"] = especiales["<|endoftext|>"]
    print(f"{n_tokens} tokens, {len(merges)} uniones", file=sys.stderr)

    w = Escritor(salida)
    w.cabecera(cfg, tokens, merges, byte_id, magia=b"VPL2" if q4 else b"VPL1")

    def mat(nombre, de_capa=True):
        if q4 and de_capa:
            w.matriz4(*cuantizar_q4(st.tensor(nombre)))
        else:
            w.matriz(*cuantizar(st.tensor(nombre)))

    mat("model.embed_tokens.weight", de_capa=False)
    for i in range(cfg["capas"]):
        p = f"model.layers.{i}."
        w.vector(st.tensor(p + "input_layernorm.weight"))
        for x in "qkv":
            mat(p + f"self_attn.{x}_proj.weight")
            w.vector(st.tensor(p + f"self_attn.{x}_proj.bias"))
        mat(p + "self_attn.o_proj.weight")
        w.vector(st.tensor(p + "post_attention_layernorm.weight"))
        for x in ("gate", "up", "down"):
            mat(p + f"mlp.{x}_proj.weight")
        if i % 6 == 0:
            print("capa", i, file=sys.stderr)
    w.vector(st.tensor("model.norm.weight"))
    if not cfg["atado"]:
        mat("lm_head.weight", de_capa=False)
    w.cerrar()
    print("listo", os.path.getsize(salida) / 1e6, "MB", file=sys.stderr)


if __name__ == "__main__":
    main()
