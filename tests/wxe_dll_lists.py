#!/usr/bin/env python3
"""A Windows library that WXE brings is named in several lists. All have to agree.

- routes/dll/NAME.txt says where each function of a 64-bit library is.
- BASE_DLLS in src/rootfs.rs, or CMD_IMPORTS in src/cmdroutes.rs for the libraries
  of cmd.exe, puts the file on drive C.
- system() in the kernel (loader/windows/pe32.rs) lets 32-bit programs import it.
- lookup() in win32/runtime.c lets them find it while they run.
"""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORE = ROOT / "libs/libwxecore"

# Has functions, but no file on drive C yet.
WITHOUT_FILE = set()
# A setup program installs it, so its own file counts while the program runs.
INSTALLED = {"vcruntime140.dll"}
# The runtime itself, which no program names in its imports.
OWN = {"wxe32.dll"}
# Programs load them by name for their window class. The other functions are missing.
WINDOW_CLASS = {"riched20.dll", "msftedit.dll"}


def names(text):
    return set(re.findall(r'"([a-z0-9_-]+\.(?:dll|drv))"', text))


def part(path, begin, end):
    text = path.read_text()
    start = text.index(begin)
    return text[start:text.index(end, start)]


routes = {f.name[:-4].lower() for f in (CORE / "routes/dll").glob("*.txt")}
files = {n.lower() for n in re.findall(r'"([^"/]+\.(?:dll|drv))"', part(CORE / "src/rootfs.rs", "BASE_DLLS", "];"), re.I)}
imports = names(part(ROOT / "kernel/src/task/loader/windows/pe32.rs", "fn system(", "\n}"))
files |= names(part(CORE / "src/cmdroutes.rs", "const CMD_IMPORTS", "\n];"))
running = names(part(CORE / "win32/runtime.c", "static u32 lookup(const void *raw", "\n}\n"))

# Both sides also take whole families of names.
def family(name):
    return name.startswith(("api-ms-win-core-", "api-ms-win-appmodel-runtime-", "api-ms-win-crt-", "kbd", "xinput"))

bad = []
def same(what, difference):
    bad.extend(f"{name}: {what}" for name in sorted(difference))

assert min(map(len, (routes, files, imports, running))) > 50, "a list was not found"
same("has functions in routes/dll, but no list puts a file on drive C",
     # Contracts do not need one, the loader knows the library behind them.
     {n for n in routes - files - WITHOUT_FILE if not n.startswith("api-ms-win-")})
same("is no longer an exception, take it out of WITHOUT_FILE", WITHOUT_FILE & files)
same("32-bit programs import it, but do not find it while they run (lookup in runtime.c)",
     {n for n in imports - running - INSTALLED if not family(n)})
same("32-bit programs find it while they run, but cannot import it (system in pe32.rs)",
     {n for n in running - imports - OWN - WINDOW_CLASS if not family(n)})
# System gaps and optional graphics providers must remain eligible for fallback
# even on installations without those files. Private dependencies must not.
providers = set(re.findall(r'"Windows/(?:System32|SysWOW64)/([^/"]+\.dll)"',
                           (CORE / "src/providers.rs").read_text()))
assert providers and "d3d12.dll" in providers
startup = names((ROOT / "kernel/src/task/loader/windows/startup.rs").read_text())
same("missing from startup fallback",
     {n for n in (files | providers) - imports - startup if not n.startswith(("api-ms-", "ext-ms-"))})
if bad:
    raise SystemExit("\n".join(bad))
print(f"Windows libraries: {len(files)} files, {len(imports)} for 32-bit programs, all lists agree")
