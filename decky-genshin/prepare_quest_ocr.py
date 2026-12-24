#!/usr/bin/env python3
"""Stage pinned Linux x86_64 OCR assets at build time, without installing wheels."""
from __future__ import annotations

import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import tempfile
from urllib.request import urlopen
from zipfile import ZipFile

from quest_ocr import ASSETS

WHEELS = (
    ("https://files.pythonhosted.org/packages/11/ac/4120dfb74c8e45cce1c664fc7f7ce010edd587ba67ac41489f7432eb9381/"
     "onnxruntime-1.20.1-cp311-cp311-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
     "5eec64c0269dcdb8d9a9a53dc4d64f87b9e0c19801d9321246a53b7eb5a7d1bc", {
         "libonnxruntime.so.1.20.1": "onnxruntime/capi/libonnxruntime.so.1.20.1",
         "ONNX-LICENSE.txt": "onnxruntime/LICENSE",
         "ONNX-ThirdPartyNotices.txt": "onnxruntime/ThirdPartyNotices.txt",
     }),
    ("https://files.pythonhosted.org/packages/ba/12/1e5497183bdbe782dbb91bad1d0d2297dba4d2831b2652657f7517bfc6df/"
     "rapidocr_onnxruntime-1.4.4-py3-none-any.whl",
     "971d7d5f223a7a808662229df1ef69893809d8457d834e6373d3854bc1782cbf",
     {name: "rapidocr_onnxruntime/models/" + name for name in ASSETS if name.endswith(".onnx")}),
)
STAGED = {
    **ASSETS,
    "ONNX-LICENSE.txt": "2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c",
    "ONNX-ThirdPartyNotices.txt": "cf7342f7ba482ef715ae58f5f497a8d3564fa255164175aea324cd293c5701a0",
}


def check(name, data, digest):
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"SHA-256 mismatch: {name}")


def prepare(root, local=None):
    out = root / "out" / "quest-ocr"
    for path in (root / "out", out):
        if path.is_symlink() or getattr(path, "is_junction", lambda: False)():
            raise ValueError("Linked output directory")
        path.mkdir(exist_ok=True)
    for url, digest, members in WHEELS:
        name = url.rsplit("/", 1)[-1]
        if local:
            data = (local / name).read_bytes()
        else:
            with urlopen(url, timeout=90) as response:
                data = response.read((20 << 20) + 1)
        check(name, data, digest)
        with ZipFile(BytesIO(data)) as archive:
            for filename, member in members.items():
                content = archive.read(member)
                check(filename, content, STAGED[filename])
                with tempfile.NamedTemporaryFile(dir=out, delete=False) as f:
                    temp = Path(f.name)
                try:
                    temp.write_bytes(content)
                    temp.replace(out / filename)
                finally:
                    temp.unlink(missing_ok=True)
                print(filename, len(content))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local", type=Path, help="Directory with both pinned .whl files for offline builds")
    prepare(Path(__file__).resolve().parent, parser.parse_args().local)
