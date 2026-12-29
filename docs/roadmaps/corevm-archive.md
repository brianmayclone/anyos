# CoreVM notes (archive)

> Moved from `CLAUDE.md` on 2026-12-29 without changes to the text below. CoreVM and its host tool are no longer in this repository, AVM (`bin/avm`) replaced them, check the source before relying on them.

## CoreVM Testing (Linux/KVM)

### Build vmctl (Host-Tool)

```bash
cd corevm/vmctl && cargo +stable build --release
```

Binary: `corevm/vmctl/target/x86_64-unknown-linux-gnu/release/corevm-vmctl`

**Wichtig**: Muss mit `cargo +stable` gebaut werden (nightly hat doppeltes alloc-Problem).
Das `linux`-Feature wird automatisch via Cargo.toml aktiviert.

### Voraussetzungen

- KVM aktiviert (`/dev/kvm` vorhanden)
- SeaBIOS: `/usr/share/seabios/bios.bin` + `vgabios.bin` (oder `/usr/share/qemu/`)
- Fuer Direct Kernel Boot: `/usr/share/qemu/linuxboot_dma.bin`

### Test-ISOs

- `corevm/test-isos/TinyCore-current.iso` — TinyCore Linux (~25MB, 32-bit, bootet komplett im RAM)
- `corevm/test-isos/ventoy-1.1.10-livecd.iso` — Ventoy Live-CD
- `corevm/test-isos/memtest86+.iso` — Memtest86+
- `corevm/test-isos/Win7Pro32bit.iso` — Windows 7 Pro 32-bit (braucht `--hpet`)

### Testmethodik: Ausgabe in Datei schreiben

**WICHTIG**: Testausgabe IMMER zuerst in eine Datei schreiben, danach mit grep/read analysieren. So kann man mehrfach in das Ergebnis schauen ohne den Test neu laufen zu lassen.

```bash
# 1. Test ausfuehren und GESAMTE Ausgabe (stdout+stderr) in Datei speichern:
corevm/vmctl/target/x86_64-unknown-linux-gnu/release/corevm-vmctl run \
  -r 512 -i corevm/test-isos/TinyCore-current.iso -b seabios -t 40 -s \
  --key 4000:enter > /tmp/corevm-test.log 2>&1

# 2. Danach gezielt nach Ergebnissen suchen:
grep -E '\[acpi\]' /tmp/corevm-test.log          # ACPI-Tabellen pruefen
grep -E '\[lapic\]' /tmp/corevm-test.log          # LAPIC-Status
grep -E '\[ioapic\].*pin' /tmp/corevm-test.log    # IOAPIC konfigurierte Pins
grep -E '\[vga-text\]' /tmp/corevm-test.log       # VGA-Text (Boot-Meldungen)
grep -E '\[kernel-scan\]' /tmp/corevm-test.log    # Kernel-Messages im RAM
grep -E 'vm-state.*PG=1' /tmp/corevm-test.log     # Kernel im Paging-Modus?
grep -E 'exit_reason' /tmp/corevm-test.log         # Wie hat die VM beendet?
grep -E '\[fw_cfg\].*DMA' /tmp/corevm-test.log    # fw_cfg DMA-Transfers
```

### TinyCore Linux booten (Referenztest)

TinyCore (32-bit) ist der primaere Regressionstest. Muss IMMER funktionieren.

```bash
# TinyCore booten: 512MB RAM, 40s Timeout, Enter nach 4s fuer Boot-Prompt
corevm/vmctl/target/x86_64-unknown-linux-gnu/release/corevm-vmctl run \
  -r 512 -i corevm/test-isos/TinyCore-current.iso -b seabios -t 40 -s \
  --key 4000:enter > /tmp/corevm-tinycore.log 2>&1

# Erwartetes Ergebnis pruefen:
grep '\[lapic\] Timer:' /tmp/corevm-tinycore.log
# -> Timer: vector=0xec mode=one-shot masked=0   (Timer laeuft!)
grep '\[ioapic\] pin' /tmp/corevm-tinycore.log
# -> pin 0 (timer), pin 1 (kbd), pin 8 (RTC), pin 9 (ACPI), pin 11 (AHCI)
grep 'fb_nonzero=[1-9]' /tmp/corevm-tinycore.log
# -> fb_nonzero=307200  (Grafik sichtbar, 1024x768)
grep 'PG=1' /tmp/corevm-tinycore.log | tail -1
# -> CR0=0x80050033 IF=1 PE=1 PG=1  (Kernel laeuft mit Paging)
```

### Ventoy Live-CD booten (64-bit Test)

Ventoy (64-bit Linux 5.10.25) testet den 64-bit ACPI/APIC-Pfad.

```bash
# Ventoy booten: 2048MB RAM, 55s Timeout, Enter nach 8s fuer GRUB
corevm/vmctl/target/x86_64-unknown-linux-gnu/release/corevm-vmctl run \
  -r 2048 -i corevm/test-isos/ventoy-1.1.10-livecd.iso -b seabios -t 55 -s \
  --key 8000:enter > /tmp/corevm-ventoy.log 2>&1

# Erwartetes Ergebnis:
grep '\[lapic\] Timer:' /tmp/corevm-ventoy.log
# -> Timer: vector=0xec mode=one-shot masked=0
grep '\[ioapic\] pin' /tmp/corevm-ventoy.log
# -> 5 Pins konfiguriert (0, 1, 8, 9, 11)
grep 'CS=0x33' /tmp/corevm-ventoy.log | head -1
# -> CS=0x33 = Userspace laeuft (Ring 3, 64-bit)
```

### Windows 7 booten (HPET erforderlich)

Windows 7 (32-bit) braucht das `--hpet` Flag, da Windows HPET als Timer-Quelle benoetigt.

```bash
# Windows 7 booten: 2048MB RAM, 120s Timeout, --hpet fuer HPET-Timer
corevm/vmctl/target/x86_64-unknown-linux-gnu/release/corevm-vmctl run \
  -r 2048 -i corevm/test-isos/Win7Pro32bit.iso -b seabios -t 120 -s \
  --hpet --key 6000:enter > /tmp/corevm-win7.log 2>&1

# Erwartetes Ergebnis pruefen:
grep '\[ioapic\] pin 2:' /tmp/corevm-win7.log
# -> pin 2: vec=0xd1 ... mask=0   (HPET Timer auf IRQ 2)
grep 'fb_nz' /tmp/corevm-win7.log | tail -1
# -> fb_nz=316414/...  (Boot-Splash sichtbar)
grep 'HPET enabled' /tmp/corevm-win7.log
# -> [vmctl] HPET enabled (--hpet flag)
```

**WICHTIG**: `--hpet` darf NICHT fuer Linux-Gaeste verwendet werden!
Linux aktiviert HPET Legacy Replacement Mode, welcher den PIT deaktiviert.
Da unser HPET-Timer per Polling (10ms Intervall) arbeitet, kommt der Interrupt
zu spaet fuer Linux's fruehen Timer-Test → Kernel Panic:
"IO-APIC + timer doesn't work! Boot with apic=debug"

### Direct Kernel Boot (wie QEMU -kernel)

Linux-Kernel direkt booten ohne ISO, via fw_cfg + linuxboot_dma.bin:

```bash
corevm/vmctl/target/x86_64-unknown-linux-gnu/release/corevm-vmctl run \
  -r 256 -b seabios -t 60 -s \
  -k /path/to/vmlinuz --initrd /path/to/initrd.gz \
  --append "console=ttyS0 quiet" > /tmp/corevm-direct.log 2>&1
```

### Keypress-Injection (Boot-Wartezeiten vermeiden)

Viele ISOs haben Boot-Prompts mit Countdown. `--key` sendet PS/2-Scancodes nach einer Verzoegerung:

```bash
--key 3000:enter              # Enter nach 3 Sekunden
--key 2000:esc --key 5000:enter   # Escape nach 2s, Enter nach 5s
--key 1000:f12                # F12 fuer Boot-Menue
--key 1000:3b                 # Raw Scancode hex (0x3B = F1)
```

Verfuegbare Key-Namen: `enter`, `esc`, `space`, `tab`, `up`, `down`, `left`, `right`, `f1`-`f10`, `f12`

**Wie es funktioniert**: Keys werden doppelt injiziert — als PS/2-Scancode (IRQ 1) UND direkt in den BIOS-Keyboard-Buffer (BDA 0x41E). Das stellt sicher, dass sowohl BIOS INT 16h als auch Guest-OS-Treiber die Eingabe erkennen.

### Diagnostik-Output

vmctl gibt automatisch alle 2 Sekunden einen State-Dump auf stderr aus:
- `[vm-state]` — RIP, CS, CR0, Protected Mode, Paging, VGA-Textzeile
- `[vm-exits]` — Exit-Typ-Verteilung (IO, MMIO, HLT, Cancel)
- `[vm-gfx]` — VGA-Modus, Framebuffer-Status
- `[vm-timer]` — BIOS Tick Counter
- `[fw_cfg]` — fw_cfg Selektor-Zugriffe und DMA-Transfers (Debug-Build)
- `[lapic]` / `[ioapic]` — Interrupt-Controller-Status (bei Exit)
- `[acpi]` — RSDP/RSDT/XSDT Tabellen-Scan (bei Exit)
- `[vga-text]` — Erste 10 Zeilen VGA-Text (bei Exit)
- `[kernel-scan]` — Kernel-Messages im RAM (APIC, panic, etc.)

Framebuffer wird bei Exit als `/tmp/corevm-framebuffer.raw` (1024x768 BGRA) gespeichert.

### HPET (High Precision Event Timer)

HPET-Emulation unter `libs/libcorevm/src/devices/hpet.rs`:
- MMIO-Device bei 0xFED0_0000 (1KB Region)
- ~14.318 MHz Counter (69.841.279 Femtosekunden pro Tick)
- 3 Timer (Timer 0-2), Timer 0 mit periodischem Modus
- Legacy Replacement Mode (Timer 0 ersetzt PIT auf IRQ 2)
- Wall-Clock-basierter Counter (std::time::Instant)

**ACPI-Tabelle**: Wird nur mit `--hpet` Flag generiert (`generate_acpi_tables_with_hpet()`).
Ohne `--hpet` wird `generate_acpi_tables()` ohne HPET-Tabelle verwendet.

**Timer-Delivery**: HPET-Interrupts werden per Polling in `corevm_poll_irqs()` geprueft.
Cancel-Timer: 10ms mit `--hpet` (fuer ~64 Hz HPET), 100ms ohne.
Windows programmiert Timer 0 auf ~300 Hz (Comparator 0xba6f).

**Bekannte Einschraenkung**: HPET Legacy Replacement Mode bricht Linux-Gaeste,
da Linux den PIT deaktiviert und HPET-Interrupts per Polling zu spaet kommen.
Deshalb ist HPET nur per `--hpet` Flag aktivierbar (fuer Windows-Gaeste).

### Bekannte Einschraenkungen

- Kein USB-Passthrough
- VGA nur Textmodus-Dump (kein grafischer Framebuffer-Viewer)
- HPET nur fuer Windows-Gaeste (`--hpet`), bricht Linux (siehe oben)
- Cancel-Timer: 100ms (Standard) bzw. 10ms (mit `--hpet`)

## CoreVM Manager — TODO (Code Review)

Priorisierte Verbesserungen fuer bessere Debuggbarkeit und Wartbarkeit. Details siehe `memory/corevm-code-review.md`.

### Prio 1: Strukturiertes Logging
- [ ] Log-Levels einfuehren (ERROR, WARN, INFO, DEBUG, TRACE) — aktuell nur print oder nichts
- [ ] Device-spezifische Log-Tags: `[corevm:ahci]`, `[corevm:ps2]`, `[corevm:pic]` statt nur `[corevm]`
- [ ] Optionales I/O-Tracing (Port-I/O und MMIO bei Bedarf loggen)
- [ ] Exit-Reason-Logging in vmd `run_vm_step()` mit Kontext (Port, Adresse, Daten)

### Prio 2: Konsistentes Error Handling in FFI
- [ ] `set_last_error()` bei JEDEM `-1` Return in `libs/libcorevm/src/ffi.rs`
- [ ] Betroffene Funktionen: `corevm_reset`, `corevm_destroy_vcpu`, `corevm_get_vcpu_regs`, `corevm_set_vcpu_regs`, `corevm_inject_interrupt`, `corevm_inject_exception`

### Prio 3: CPU-Register-Dump bei VM-Crash
- [ ] Bei Shutdown/Error in vmd: RIP, RSP, CS, CR0, CR3, RFLAGS ausgeben
- [ ] Fehler-Kontext in Status-Messages (z.B. `error 0 triple fault at RIP=0x7C00`)

### Prio 4: Gemeinsame Konstanten
- [ ] `SHM_HEADER`, `SHM_SIZE`, State-Konstanten in gemeinsame Datei auslagern (aktuell dupliziert in vmmanager + vmd)

### Prio 5: vmmanager modularisieren
- [ ] `apps/vmmanager/src/main.rs` (~2800 Zeilen) aufteilen: `config.rs`, `ipc.rs`, `ui/sidebar.rs`, `ui/settings.rs`, `ui/canvas.rs`

### Prio 6: Config-Parsing deduplizieren
- [ ] VM-Config wird unabhaengig in vmmanager (`load_vm_config`) und vmd (`read_vm_config`) geparst — gemeinsame Library oder synchronisierte Parser

### Prio 7: IPC-Protokoll verbessern
- [ ] Command-Ack (vmd bestaetigt Empfang)
- [ ] Sequenznummern fuer Commands/Responses
- [ ] CMD_BUF erweitern (aktuell nur 512 Bytes, 1 Command gleichzeitig)

### Prio 8: Device-Pointer-Pattern
- [ ] 10 raw `*mut` Pointer in `Vm` struct (`libs/libcorevm/src/vm.rs`) refactorn — mindestens in separates Struct kapseln

### Prio 9: Pause/Resume
- [ ] `VmState::Paused` existiert als Enum aber kein `cmd_pause()`/`cmd_resume()` in vmd

### Prio 10: AHCI Memory Leak
- [ ] `core::mem::forget(ahci)` in `ffi.rs corevm_setup_ahci()` — kein Cleanup bei `corevm_destroy()`. AHCI als `Option<Box<Ahci>>` in Vm speichern.

---
