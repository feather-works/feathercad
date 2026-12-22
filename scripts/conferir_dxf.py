#!/usr/bin/env python3
"""Confere DXF gravados pelo FeatherCAD com leitores de fora: `ezdxf` (leitura estrita e `audit()`) e, se houver, o
ODA File Converter (abre, audita e converte para R2018; o resultado tem de ter os mesmos objetos).

Uso: conferir_dxf.py <arquivo.dxf ou pasta>...   (o ezdxf num venv: `pip install ezdxf`)

O conversor da ODA abre uma janela; para rodar sem ela, aponte QT_QPA_PLATFORM=offscreen e QT_QPA_PLATFORM_PLUGIN_PATH
para uma pasta com o `libqoffscreen.so` do mesmo Qt. Nenhum dos dois é o AutoCAD: abrir nele continua por conferir.
"""
import collections
import pathlib
import shutil
import subprocess
import sys
import tempfile

import ezdxf


def tipos(doc):
    """Quantas entidades de cada tipo há no modelo, no papel e nos blocos (a ODA troca a POLYLINE do R12 por LWPOLYLINE)."""
    return collections.Counter(e.dxftype().replace("LWPOLYLINE", "POLYLINE") for bloco in doc.blocks for e in bloco)


def main():
    arquivos = []
    for a in map(pathlib.Path, sys.argv[1:]):
        arquivos += sorted(a.glob("*.dxf")) if a.is_dir() else [a]
    if not arquivos:
        sys.exit(__doc__)
    ruins, lidos = 0, {}
    for a in arquivos:
        try:
            doc = ezdxf.readfile(a)
            auditoria = doc.audit()
        except Exception as e:  # qualquer falha de leitura reprova o arquivo
            print(f"RUIM  {a.name}: {e!r}")
            ruins += 1
            continue
        problemas = auditoria.errors + auditoria.fixes
        lidos[a.name] = tipos(doc)
        for p in problemas:
            print(f"RUIM  {a.name}: {p.message}")
        ruins += bool(problemas)
    print(f"ezdxf {ezdxf.__version__}: {len(arquivos)} arquivos, {ruins} com problema")

    oda = shutil.which("ODAFileConverter")
    if not oda:
        print("ODA File Converter: não instalado, não conferido")
        sys.exit(ruins > 0)
    ruins_oda = 0
    with tempfile.TemporaryDirectory() as entrada, tempfile.TemporaryDirectory() as saida:
        for a in arquivos:
            shutil.copy(a, entrada)
        # Versão, formato, sem subpastas, com auditoria.
        subprocess.run([oda, entrada, saida, "ACAD2018", "DXF", "0", "1"], check=False, capture_output=True, timeout=600)
        for a in arquivos:
            convertido, erro = pathlib.Path(saida, a.name), pathlib.Path(saida, a.name + ".err")
            if erro.exists() or not convertido.exists():
                print(f"RUIM  ODA {a.name}:", erro.read_text(errors="replace")[:1500] if erro.exists() else "não converteu")
                ruins_oda += 1
            elif a.name in lidos and (depois := tipos(ezdxf.readfile(convertido))) != lidos[a.name]:
                print(f"RUIM  ODA {a.name}: antes {dict(lidos[a.name] - depois)}, depois {dict(depois - lidos[a.name])}")
                ruins_oda += 1
    print(f"ODA File Converter: {len(arquivos)} arquivos, {ruins_oda} com problema")
    sys.exit(ruins + ruins_oda > 0)


if __name__ == "__main__":
    main()
