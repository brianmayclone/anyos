#!/usr/bin/env python3
"""Build a standalone HTML comparison from two anybench_linux logs."""
import argparse
import html
import re
from pathlib import Path
from statistics import median

TESTS = {
    "sieve": ("Primzahlsieb", "Mio. Primzahlen/s", 1e6),
    "sort": ("Sortieren", "Mio. Elemente/s", 1e6),
    "matrix": ("Matrixmultiplikation", "Mrd. Operationen/s", 1e9),
    "image": ("Bildfilter", "Mio. Pixel/s", 1e6),
    "compress": ("Textkompression", "MiB/s", 2**20),
    "copy": ("Speicherkopie", "GiB/s", 2**30),
    "metadata": ("Dateimetadaten", "Mio. stat-Aufrufe/s", 1e6),
    "read": ("4 KiB lesen", "Mio. Lesezyklen/s", 1e6),
}


def load(path):
    raw = path.read_bytes()
    if raw.count(b"ANYCOMPARE DONE") != 1:
        raise ValueError(f"{path}: expected one completed run")
    values = {key: [] for key in TESTS}
    for key, count, elapsed in re.findall(rb"ANYCOMPARE (\w+) (\d+) (\d+)", raw):
        if not int(elapsed) or not int(count):
            raise ValueError("Invalid sample")
        values[key.decode()].append(int(count) * 1e6 / int(elapsed))
    if any(len(v) != 3 for v in values.values()):
        raise ValueError(f"{path}: expected three samples per test")
    return values


def report(host, guest, setup):
    parts = ['''<!doctype html><html lang="de"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>anyBench · Linux und LXE</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#f3f5fa;color:#192637;font:16px/1.5 system-ui}
main{max-width:980px;margin:auto;padding:5vw 3vw}header{color:#fff;border-radius:22px;padding:32px;background:linear-gradient(120deg,#102138,#19396a)}
h1{font-size:clamp(24px,4vw,40px);margin:8px 0;letter-spacing:-.04em}header b{color:#81dceb}
h2{font-size:19px;margin:26px 0 10px}p,small{color:#52657e}header p{color:#d5e0f1;margin:0}
details{background:white;border-radius:14px;padding:14px 18px;margin:6px 0;font-variant-numeric:tabular-nums}
summary{display:grid;grid-template-columns: minmax(180px,1fr) 2fr 90px;gap:14px;cursor:pointer;align-items:center}
summary:hover b{color:#1364ab}summary b:before{content:'＋ ';color:#52728c}details[open] summary b:before{content:'− '}
small{display:block}strong{white-space:nowrap;text-align:right;font-size:20px}i{display:block;height:8px;border-radius:6px;margin:5px 0}
.host{background:#a9bad0}.guest{background:#007e84}table{width:100%;text-align:right;padding-top:12px}
td:first-child,th:first-child{text-align:left}th,td{padding:5px}footer{margin-top:24px;color:#52657e;font-size:14px}
@media(max-width:640px){summary{grid-template-columns:1fr auto}summary div{grid-row:2;grid-column:span 2}table{font-size:12px}th,td{padding:3px}}
</style><main><header><b>anyBench &nbsp; / &nbsp; Systemvergleich</b><h1>Linux direkt und anyOS mit LXE</h1>
<p>''', html.escape(setup), '''</p></header>
<p>Median aus drei Durchläufen je Test. Linux auf dem Host ist die Referenz (100 %).
Jede Zeile zeigt oben Linux in Grau und unten LXE in Petrol. Für die einzelnen Messwerte eine Zeile öffnen.</p>''']
    for key, (title, unit, scale) in TESTS.items():
        if key in ("sieve", "metadata"):
            parts.append("<h2>" + ("Rechenleistung und Speicher" if key == "sieve" else "Dateizugriffe") + "</h2>")
        ratio = median(guest[key]) / median(host[key])
        percent = f"{ratio*100:.1f}".replace(".", ",")
        parts.append(f'''<details><summary><span><b>{title}</b><small>{unit}</small></span>
<div><i class="host" style="width:{100/max(1,ratio):.2f}%"></i>
<i class="guest" style="width:{100*ratio/max(1,ratio):.2f}%"></i></div>
<strong>{percent} %</strong></summary>''')
        parts.append("<table><tr><th>System</th><th>1</th><th>2</th><th>3</th><th>Median</th></tr>")
        for label, series in [("Linux", host[key]), ("LXE", guest[key])]:
            cells = "".join(f"<td>{v/scale:.3f}</td>".replace(".", ",") for v in [*series, median(series)])
            parts.append(f"<tr><th>{label}</th>{cells}</tr>")
        parts.append("</table></details>")
    parts.append('''<footer>Ein Thread, jeweils etwa 1,5 Sekunden pro Messung. Die Dateitests verwenden eine auf beiden Systemen lokal erzeugte Datei in /tmp. Ein Lesezyklus setzt die Position zurück und liest dieselben 4 KiB aus dem warmen Cache. Die Messung umfasst Linux-Kompatibilität, Dateisystem und Virtualisierung. Sie misst weder die Rohleistung der NVMe noch die GPU oder die Zeit bis zur ersten Fensteranzeige.</footer></main></html>''')
    return "".join(parts)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for name in ("host", "guest", "output"):
        cli.add_argument(name, type=Path)
    cli.add_argument("--setup", required=True)
    args = cli.parse_args()
    args.output.write_text(report(load(args.host), load(args.guest), args.setup), encoding="utf-8")
