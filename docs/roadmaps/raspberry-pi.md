# Raspberry Pi 4 and 5 plan

> Moved from `CLAUDE.md` on 2026-12-29 without changes to the text below. ARM64 work happens on its own branch, check the source before relying on them.

## Raspberry Pi 4/5 Port — Implementierungsplan

Ziel: Bootfaehiges SD-Karten-Image das anyOS auf Raspberry Pi 4 (BCM2711) und Pi 5 (BCM2712) startet.

### Ausgangslage

Der ARM64-Port ist bereits weit fortgeschritten (Branch `feat/arm64`):
- **Bereits fertig**: Boot (EL2→EL1), MMU-Setup, GICv3, Generic Timer, SMP (PSCI), Syscall-Dispatch (SVC #0), Kontextwechsel, VMSAv8-A Paging (4-Level), Physical Memory Manager, HAL-Abstraktion, Exception Handling
- **Build-System**: Komplett dual-arch (CMake + Cargo), `aarch64-anyos.json` Target, `link_arm64.ld` Linker-Script
- **Portabel (kein Aenderungsbedarf)**: VFS, TCP/IP-Stack, IPC, Sync-Primitives, Syscall-Handler, Crypto, Graphics

### Delta: QEMU virt → Raspberry Pi 4/5

| Komponente | QEMU virt (aktuell) | RPi 4 (BCM2711) | RPi 5 (BCM2712) |
|---|---|---|---|
| RAM-Basis | `0x40000000` | `0x00000000` | `0x00000000` |
| UART (PL011) | `0x09000000` | `0xFE201000` | `0x107D001000` |
| GIC | GICv3 @ `0x08000000` | GICv2 @ `0xFF841000` | GICv3 |
| SD/eMMC | virtio-blk | EMMC2 @ `0xFE340000` | EMMC2 @ `0x1000FFF000` |
| GPU/FB | virtio-gpu | VideoCore VI (Mailbox) | VideoCore VII (Mailbox) |
| USB | virtio | xHCI (VL805 PCIe) | xHCI (RP1) |
| Ethernet | virtio-net | GENET @ `0xFD580000` | RP1 PCIe NIC |
| Boot | `-kernel` Flag | config.txt + kernel8.img | config.txt + kernel_2712.img |
| SMP | PSCI `hvc #0` | PSCI `smc #0` (EL3 Firmware) | PSCI `smc #0` |
| PCIe | Keins | BCM2711 PCIe root @ `0xFD500000` | RP1 PCIe |

### Phase 1: DTB-Parser + Hardware-Abstraktion (Grundlage)

**Warum zuerst**: Ohne DTB-Parser muss jede MMIO-Adresse hardcoded werden. Ein DTB-Parser macht den Kernel auf RPi4, RPi5 UND QEMU virt gleichzeitig lauffaehig.

- [ ] **DTB/FDT-Parser implementieren** (`kernel/src/drivers/dtb.rs`)
  - X0 enthaelt DTB-Physadresse beim Boot (bereits in `boot.S` gesichert)
  - FDT-Header parsen (magic `0xD00DFEED`, struct/strings/mem-rsvmap Offsets)
  - Node-/Property-Iterator (kein Alloc noetig, arbeitet direkt auf dem DTB-Blob)
  - Properties lesen: `reg`, `compatible`, `#address-cells`, `#size-cells`, `interrupts`
  - Convenience: `find_node("/soc/serial@...")`, `get_property_u32()`, `get_property_str()`
  - **Memory-Detection aus DTB** statt hardcoded 512 MiB — `/memory@0` Node lesen

- [ ] **Board-Detection via DTB** (`kernel/src/arch/arm64/board.rs`)
  - `compatible` Property des Root-Nodes lesen
  - Enum: `Board::QemuVirt`, `Board::RaspberryPi4`, `Board::RaspberryPi5`
  - MMIO-Basisadressen pro Board (UART, GIC, EMMC, Mailbox, GPIO)
  - Globale `BOARD_INFO` Struktur, einmalig beim Boot initialisiert

- [ ] **UART dynamisch konfigurieren**
  - `serial.rs` PL011-Basisadresse aus DTB oder Board-Info statt hardcoded `0x09000000`
  - Fruehe serielle Ausgabe (vor DTB): Kernel-Kommandozeile oder Board-spezifischer Fallback

### Phase 2: GICv2-Treiber (RPi 4)

RPi 4 hat GICv2 (nicht GICv3 wie QEMU virt). RPi 5 hat GICv3, also reicht der bestehende Treiber dort.

- [ ] **GICv2-Treiber** (`kernel/src/arch/arm64/gicv2.rs`)
  - Distributor (GICD): `GICD_CTLR`, `GICD_ISENABLER`, `GICD_ITARGETSR`, `GICD_IPRIORITYR`, `GICD_ICPENDR`
  - CPU Interface (GICC): `GICC_CTLR`, `GICC_PMR`, `GICC_IAR`, `GICC_EOIR`
  - MMIO-Register statt System-Register (anders als GICv3)
  - Gleiche API wie `gic.rs`: `init()`, `enable_irq()`, `ack()`, `eoi()`

- [ ] **GIC-Abstraktion** — `exceptions.rs` waehlt GICv2/v3 je nach Board
  - HAL `irq_eoi()` Stub ausfuellen (derzeit no-op)
  - IPI-Senden via GIC (derzeit Stub in `hal.rs`)

### Phase 3: SD-Karten-Treiber (EMMC2)

Ohne Storage kein Dateisystem, ohne Dateisystem kein Userspace.

- [ ] **EMMC2/SDHCI-Treiber** (`kernel/src/drivers/storage/emmc.rs`)
  - SDHCI-kompatibles Interface (SD Host Controller Spec 3.0)
  - Register: `CMDTM`, `DATA`, `STATUS`, `CONTROL0/1`, `IRPT_MASK`, `IRPT_EN`
  - Initialisierung: Reset, Clock-Setup (400kHz init → 25/50MHz), Voltage, Bus-Width
  - CMD0 (GO_IDLE), CMD8 (SEND_IF_COND), ACMD41 (SD_SEND_OP_COND), CMD2/CMD3 (Identify)
  - CMD17 (READ_SINGLE_BLOCK), CMD18 (READ_MULTIPLE_BLOCK)
  - CMD24 (WRITE_BLOCK), CMD25 (WRITE_MULTIPLE_BLOCK)
  - DMA oder PIO-Modus (PIO zuerst fuer Einfachheit)
  - 512-Byte Sektoren, Block-Device-Interface fuer VFS (`read_sector`, `write_sector`)
  - RPi4 EMMC2: `0xFE340000`, RPi5: `0x1000FFF000` (aus DTB)

- [ ] **Block-Device in VFS einhaengen**
  - `drivers/hal.rs` Storage-Treiber registrieren
  - `fs/mod.rs` Root-Filesystem von SD-Karte mounten (exFAT oder FAT32)

### Phase 4: Userspace auf ARM64

Der Syscall-Pfad ist fertig (SVC #0 → dispatch_inner), aber der Loader startet noch keinen Userspace.

- [ ] **ARM64 User-Mode-Entry** (`kernel/src/task/loader.rs`)
  - `jump_to_user_mode_arm64()`: `ELR_EL1` = Entry-Point, `SPSR_EL1` = EL0 + IRQ-enabled, SP_EL0 = User-Stack, `ERET`
  - ELF-Loader: `is_compat32` ignorieren auf ARM64, nur AArch64-ELFs
  - `fork_return_to_user_arm64()`: Kontext aus `CpuContext` wiederherstellen, `ERET`

- [ ] **FPU/NEON Save/Restore** (`kernel/src/arch/arm64/fpu.rs`)
  - `fpu_save()`: Q0-Q31 (32×128-bit), FPCR, FPSR speichern
  - `fpu_restore()`: Q0-Q31, FPCR, FPSR wiederherstellen
  - HAL-Stubs in `hal.rs` ausfuellen (derzeit no-op)
  - Lazy FPU-Switching: CPACR_EL1.FPEN trap bei erstem FP-Zugriff

- [ ] **Init-Prozess starten**
  - ARM64-Pfad in `kernel_main()` — nach Storage-Init: `/System/bin/init` laden
  - Compositor, Login, Shell-Kette wie auf x86

### Phase 5: Framebuffer / GPU (Grafische Ausgabe)

- [ ] **VideoCore Mailbox Interface** (`kernel/src/drivers/gpu/vc_mailbox.rs`)
  - Mailbox-Register: RPi4 `0xFE00B880`, RPi5 aus DTB
  - Property-Tags Channel (Channel 8): Request/Response Protocol
  - Tag `0x00040001` (Allocate Buffer), `0x00048003` (Set Physical Size), `0x00048004` (Set Virtual Size), `0x00048005` (Set Depth), `0x00040008` (Get Pitch)
  - Framebuffer-Adresse aus Mailbox-Response → MMIO-Mapping

- [ ] **Framebuffer-Treiber** (`kernel/src/drivers/gpu/rpi_fb.rs`)
  - 1920×1080 (oder HDMI EDID), 32bpp BGRA
  - Linear Framebuffer schreiben (kompatibel mit bestehendem `graphics/` Code)
  - Compositor-Integration: Framebuffer-Adresse an `graphics/framebuffer.rs` uebergeben
  - HDMI-Aufloesung aus config.txt oder EDID

### Phase 6: USB + Eingabegeraete

- [ ] **xHCI USB-Treiber** (bereits teilweise vorhanden fuer x86 PCI)
  - RPi4: VL805 xHCI ueber PCIe (braucht minimalen PCIe-Root-Complex-Treiber)
  - RPi5: RP1-integrierter xHCI
  - USB-HID: Tastatur + Maus fuer Compositor

- [ ] **GPIO / UART-Konsole als Fallback-Input**
  - Serielle Konsole ueber PL011 (bereits implementiert)
  - Nutzbar fuer headless Betrieb oder Debug

### Phase 7: Netzwerk

- [ ] **GENET Ethernet-Treiber** (RPi 4) (`kernel/src/drivers/net/genet.rs`)
  - BCM54213PE PHY, MMIO @ `0xFD580000`
  - DMA-Deskriptor-Ringe (TX/RX)
  - MDIO fuer PHY-Konfiguration (Auto-Negotiation, Link-Status)
  - MAC-Adresse aus OTP oder DTB

- [ ] **RPi 5 Netzwerk** — RP1-integriert, PCIe-Anbindung
  - Aehnlich wie GENET aber andere Register-Map

- [ ] **WiFi (optional)** — RPi hat Broadcom BCM43xx WiFi
  - Braucht Firmware-Blob + WPA Supplicant — deutlich aufwaendiger
  - Erstmal nur Ethernet, WiFi spaeter

### Phase 8: SD-Karten-Image erstellen

- [ ] **Boot-Partition (FAT32)** — RPi Firmware erwartet:
  - `bootcode.bin` (nur RPi4, RPi5 hat SPI-Flash)
  - `start4.elf` / `start4cd.elf` (VideoCore Firmware)
  - `fixup4.dat` / `fixup4cd.dat`
  - `bcm2711-rpi-4-b.dtb` / `bcm2712-rpi-5-b.dtb` (Standard-DTBs)
  - `config.txt`: `arm_64bit=1`, `kernel=kernel8.img`, `enable_uart=1`, `disable_overscan=1`
  - `kernel8.img` — anyOS Kernel (flat binary, kein ELF)
  - `cmdline.txt` (optional)

- [ ] **System-Partition (exFAT)** — anyOS Root-Filesystem:
  - `/System/bin/` — CLI-Programme (ARM64)
  - `/Applications/` — GUI-Apps (ARM64)
  - `/System/lib/` — Shared Libraries (ARM64)
  - `/System/fonts/` — Schriftarten
  - `/System/icons/` — Icon-Pakete (ico.pak)

- [ ] **mkimage erweitern** (`tools/mkimage/`)
  - `--rpi4` / `--rpi5` Flag: GPT mit 2 Partitionen (FAT32 Boot + exFAT Root)
  - RPi-Firmware-Dateien in Boot-Partition kopieren
  - Kernel als flat binary (objcopy -O binary) statt ELF
  - `config.txt` generieren

- [ ] **Build-Target** (`cmake/Targets.cmake`)
  - `rpi4-image` / `rpi5-image` Target
  - `dd if=anyos-rpi4.img of=/dev/sdX bs=4M` zum Schreiben auf SD-Karte
  - Alternativ: komprimiertes Image (`.img.gz`) zum Download

### Phase 9: SMP auf RPi

- [ ] **PSCI via SMC** statt HVC
  - RPi4 EL3 Firmware (ARM Trusted Firmware) erwartet `smc #0` statt `hvc #0`
  - `smp.rs` + `ap_startup.S`: Kondition auf Board-Typ
  - `CPU_ON` function ID: `0xC4000003` (gleich, nur SMC statt HVC)

- [ ] **Per-CPU Kernel-Stacks**
  - HAL-Stubs `set_kernel_stack_for_cpu` / `get_kernel_stack_for_cpu` ausfuellen
  - `TPIDR_EL1` fuer per-CPU-Daten (bereits im Kontextwechsel gesichert)

- [ ] **cpu_count aus DTB**
  - `/cpus/cpu@N` Nodes zaehlen statt hardcoded `1`

### Priorisierung / Reihenfolge

```
Phase 1 (DTB + Board-Detection)     → Grundlage fuer alles
  ↓
Phase 2 (GICv2)                      → Interrupts auf RPi4
  ↓
Phase 3 (EMMC2 SD-Treiber)          → Storage / Dateisystem
  ↓
Phase 4 (Userspace ARM64)           → Programme ausfuehren
  ↓
Phase 8 (SD-Image)                   → Erstes bootbares Image (Text-only via UART)
  ↓
Phase 5 (Framebuffer)               → Grafische Ausgabe
  ↓
Phase 6 (USB HID)                    → Tastatur/Maus
  ↓
Phase 7 (Netzwerk)                   → Ethernet
  ↓
Phase 9 (SMP)                        → Alle 4 Kerne nutzen
```

**Meilenstein 1** (Phase 1-4 + 8): Kernel bootet auf RPi4, Shell ueber UART, Programme von SD-Karte
**Meilenstein 2** (+ Phase 5-6): GUI-Desktop auf HDMI mit USB-Tastatur/Maus
**Meilenstein 3** (+ Phase 7, 9): Voller Desktop mit Netzwerk und 4 Kernen

### QEMU raspi4b Emulation

QEMU 9.0+ unterstuetzt `-M raspi4b` (Cortex-A72 x4, BCM2711). Emuliert: UART, GICv2, Mailbox, SDHCI, GPIO, Timer, Framebuffer. NICHT emuliert: PCIe, GENET Ethernet, xHCI USB, WiFi.

```bash
qemu-system-aarch64 -M raspi4b -m 2G -kernel kernel8.img \
  -dtb bcm2711-rpi-4-b.dtb -sd anyos-rpi4.img -serial stdio -display none
```

Kernel muss flat binary sein: `objcopy -O binary kernel.elf kernel8.img` (Ladeadresse `0x80000`).

Phase 1-5 in QEMU entwickelbar, Phase 6+ (USB/Ethernet) braucht echte Hardware.
