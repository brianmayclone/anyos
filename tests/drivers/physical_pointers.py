#!/usr/bin/env python3
"""No driver may use a physical address as a pointer.

Only native anyOS processes map low memory at its physical address. In a Linux
or Windows program such an access is a fault inside the kernel. Drivers use
memory::physmap::ptr instead.
"""
import pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
CAST = re.compile(r"(?<!\w)[\w.]*phys\w*(?:\[[^\]]*\]|\.as_u64\(\))?(?: as u(?:64|size))?\s+as \*(?:mut|const)\b(?! \(\))"
                  r"|(?<![\w>])\([^()]*\b[\w.]*phys(?:_\w+)?\b[^()]*\)\s+as \*(?:mut|const)\b(?! \(\))")
# Display memory, used only while the desktop draws
KNOWN = {"kernel/src/drivers/gpu/vbox_vga.rs": 2}


def casts(text):
    code = re.sub(r"//[^\n]*", "", text)
    return [m.group(0) for m in CAST.finditer(code)]


for bad in ("self.sq_phys as *mut u8", "(prp_phys + i * 8) as *mut u64", "p.as_u64_phys as *const u8",
            "ring.phys[0] as *mut T", "phys.as_u64() as *mut u8", "phys as usize as *mut u8", "copy(phys as u64 as *const u8, to)"):
    assert casts(bad), bad
for good in ("ptr::<u64>(phys)", "phys_to_virt(phys) as *mut u8", "dma_ptr(cursor_phys) as *mut u32",
             "dma_ptr::<u16>(bounce_phys) as *const u16", "// phys as *mut u8"):
    assert not casts(good), good

failed = False
for folder in ("kernel/src/drivers", "drivers"):
    for file in sorted((ROOT / folder).rglob("*.rs")):
        name = str(file.relative_to(ROOT))
        if "/arm/" in name:
            continue
        found = casts(file.read_text())
        if len(found) != KNOWN.get(name, 0):
            failed = True
            print(f"{name}: {found}")
sys.exit("physical addresses used as pointers" if failed else print("PASS no physical address used as a pointer"))
