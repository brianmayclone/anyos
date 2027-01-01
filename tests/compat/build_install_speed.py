#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build the same program as an MSI and an NSIS setup, to measure installations.

build_install_speed.py OUTDIR   needs wixl and makensis in PATH

2,000 files with 90 MB in 100 folders and 500 registry values, the same
bytes on every computer. Half of each file can be compressed.
"""
from pathlib import Path
import random
import subprocess
import sys
import tempfile

PRODUCT = "4B0E2C5A-6D0B-4F0B-9B52-0C6B35C0A001"
FOLDERS, FILES, VALUES = 100, 2000, 500


def tree(root):
    """Write the files and return them by folder."""
    chance = random.Random(2699)
    words = [bytes(chance.choices(b"abcdefghijklmnopqrstuvwxyz ", k=8)) for _ in range(500)]
    folders = [[] for _ in range(FOLDERS)]
    for i in range(FILES):
        # Mostly small files, as in real programs
        size = chance.choice([2, 5, 9, 14, 4, 40, 90]) * 1024 + chance.randrange(900)
        if i % 20 == 0:
            size += 400 * 1024
        text = b"".join(chance.choices(words, k=size // 16))
        path = root / f"d{i % FOLDERS:03}" / f"f{i:04}.dat"
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(text + chance.randbytes(size - len(text)))
        folders[i % FOLDERS].append(path)
    return folders


def msi(out, folders):
    rows, refs = [], []
    values = iter(range(VALUES))
    for i, files in enumerate(folders):
        rows.append(f'<Directory Id="D{i}" Name="d{i:03}">')
        for path in files:
            name = path.stem
            registry = "".join(
                f'<RegistryValue Root="HKLM" Key="Software\\AnyosSpeed\\k{v % 50}" Name="v{v}" Type="string" Value="value {v}"/>'
                for v in [next(values, None)] if v is not None)
            rows.append(f'<Component Id="C{name}" Guid="*"><File Id="{name}" Source="{path}" KeyPath="yes"/>{registry}</Component>')
            refs.append(f'<ComponentRef Id="C{name}"/>')
        rows.append("</Directory>")
    source = out / "speed.wxs"
    source.write_text(f'''<?xml version="1.0"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
<Product UpgradeCode="4B0E2C5A-6D0B-4F0B-9B52-0C6B35C0A002" Id="{PRODUCT}" Name="anyOS install speed" Language="1033" Version="1.0.0" Manufacturer="anyOS">
<Package InstallerVersion="200" Compressed="yes"/><Media Id="1" Cabinet="speed.cab" EmbedCab="yes"/>
<Directory Id="TARGETDIR" Name="SourceDir"><Directory Id="ProgramFilesFolder"><Directory Id="INSTALLDIR" Name="AnyosSpeedMsi">
{"".join(rows)}
</Directory></Directory></Directory>
<Feature Id="Main" Title="Speed" Level="1">{"".join(refs)}</Feature>
</Product></Wix>''')
    subprocess.run(["wixl", "-o", "speed.msi", source.name], cwd=out, check=True)
    source.unlink()


def nsis(out, root):
    script = out / "speed.nsi"
    values = "\n".join(f'WriteRegStr HKLM "Software\\AnyosSpeedNsis\\k{v % 50}" "v{v}" "value {v}"' for v in range(VALUES))
    script.write_text(f'''Unicode true
Name "anyOS install speed"
OutFile "speed.exe"
RequestExecutionLevel admin
SilentInstall silent
SilentUnInstall silent
InstallDir "C:\\AnyosSpeedNsis"
Section
  SetOutPath "$INSTDIR"
  File /r "{root}/*"
  {values}
  WriteUninstaller "$INSTDIR\\remove.exe"
  IfErrors 0 +2
  SetErrorLevel 12
SectionEnd
Section "Uninstall"
  RMDir /r "$INSTDIR"
  DeleteRegKey HKLM "Software\\AnyosSpeedNsis"
  IfErrors 0 +2
  SetErrorLevel 13
SectionEnd
''')
    subprocess.run(["makensis", "-V2", script.name], cwd=out, check=True)
    script.unlink()


def main():
    out = Path(sys.argv[1]).resolve()
    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=out) as work:
        root = Path(work)
        folders = tree(root)
        msi(out, folders)
        nsis(out, root)
        size = sum(path.stat().st_size for files in folders for path in files)
        print(f"{FILES} files, {size} bytes")
    for path in sorted(out.iterdir()):
        print(path.name, path.stat().st_size)


if __name__ == "__main__":
    main()
