#!/usr/bin/env python3
"""Baja la Wikipedia en español de Hugging Face («wikimedia/wikipedia»), la
versión más nueva que haya. Corre en el CI. Uso: wiki_bajar.py carpeta"""
import sys

from huggingface_hub import HfApi, snapshot_download

carpeta = sys.argv[1]
archivos = HfApi().list_repo_files("wikimedia/wikipedia", repo_type="dataset")
versiones = sorted({a.split("/")[0] for a in archivos if "/" in a and a.split("/")[0].endswith(".es")})
if not versiones:
    sys.exit("no encontré la Wikipedia en español en el repositorio")
version = versiones[-1]
print("versión:", version, file=sys.stderr)
snapshot_download(
    repo_id="wikimedia/wikipedia",
    repo_type="dataset",
    allow_patterns=f"{version}/*",
    local_dir=carpeta,
)
