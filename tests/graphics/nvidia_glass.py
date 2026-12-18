#!/usr/bin/env python3
"""Build the native Blackwell pass from the compositor's own fragment source."""
from pathlib import Path
import re, subprocess, struct, tempfile, argparse
ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "drivers/gpu/nvidia"
FRAG = ROOT / "system/compositor/compositor/src/glass.frag"

def generate():
    text = FRAG.read_text().split("void main() {", 1)[1].rsplit("}", 1)[0]
    text = re.sub(r"//[^\n]*", "", text)
    text = re.sub(r"\b(\d+\.\d+)\b", r"\1f", text)
    text = re.sub(r"\b(\w+)\.xy\b", r"vec2(\1.x,\1.y)", text)
    text = text.replace("sqrt(", "sqrtf(")
    text = re.sub(r"texture2D\(scene, ([^)]+)\)\.([rgb])",
                  lambda m: f"sample<{dict(r=16,g=8,b=0)[m[2]]}>(scene,w,h,{m[1]})", text)
    text = text.replace("texture2D(frost, uv).rgb",
                        "vec3(component(frost[i],16),component(frost[i],8),component(frost[i],0))")
    return text.replace("gl_FragColor = vec4(color, 1.0f);",
                        "out[i] = 0xff000000u | (pack(color.x)<<16) | (pack(color.y)<<8) | pack(color.z);")

def extract(data):
    """Check linked text, parameter layout, register count and stack usage."""
    assert data[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<H", data, 18)[0] == 190
    offset, = struct.unpack_from("<Q", data, 40)
    stride, count, names = struct.unpack_from("<3H", data, 58)

    def section(i):
        start, size = struct.unpack_from("<QQ", data, offset + stride*i + 24)
        return data[start:start+size]

    sections = {}
    strings = section(names)
    for i in range(count):
        pos, = struct.unpack_from("<I", data, offset + stride*i)
        sections[strings[pos:strings.index(0, pos)].decode()] = section(i)
    for name in (".rel.text.glass", ".rela.text.glass", ".nv.constant2.glass"):
        assert not sections.get(name)
    assert sections[".nv.constant0.glass"] == bytes(0x380 + 80)

    def info(name, key):
        blob = sections[name]
        while blob:
            form, attr, size = struct.unpack_from("<BBH", blob)
            if form == 4 and attr == key:
                yield blob[4:4+size]
            blob = blob[4+size if form == 4 else 4:]

    assert [v[4:] for v in info(".nv.info", 0x2f)] == [struct.pack("<I", 40)]
    assert all(v[4:] == bytes(4) for v in info(".nv.info", 0x11))
    assert next(info(".nv.info.glass", 10))[4:] == struct.pack("<HH", 0x380, 80)
    params = [struct.unpack_from("<HH", p, 4) for p in info(".nv.info.glass", 0x17)]
    assert sorted(params) == list(enumerate((0, 8, 16, 24, 28, 32, 48, 64)))
    code = sections[".text.glass"]
    assert 0 < len(code) <= 16384 and len(code) % 128 == 0
    return code

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nvcc", default="nvcc")
    parser.add_argument("--regenerate", action="store_true")
    parser.add_argument("--cubin", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp)
        (path/"glass.inc").write_text(generate())
        binary = path/"glass.cubin"
        subprocess.run([args.nvcc, "-I", path, "--cubin", "-arch=sm_120", "-Xptxas=-v",
                        SRC/"glass.cu", "-o", binary], check=True)
        code = extract(binary.read_bytes())
        target = SRC/"glass.sm120"
        if args.regenerate:
            target.write_bytes(code)
        assert target.read_bytes() == code, "unexpected shader or compiler change"
        if args.cubin:
            args.cubin.write_bytes(binary.read_bytes())
        print(f"PASS SM120 compositor shader, {len(code)} bytes, 40 registers, 80 parameter bytes")
