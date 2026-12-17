# AMD VCN 3.1.2 unter anyOS

Der Treiber in `drivers/gpu/amd/vcn.rs` erzeugt die Befehle für VCN selbst.
Der Hardwaretest hat diese Befehle auf der integrierten GPU von Granite
Ridge über einen separaten libdrm-Testtransport ausgeführt. Der neue
PCI-Bootpfad des anyOS-Kernels hat die Vorbereitung beider Firmwaredateien
in der VM bestanden. Die aktiven Hardwarebefehle für den
AMD-Sicherheitsprozessor (PSP) und den System Management Controller (SMU)
wurden mit aufzeichnenden Testtransporten geprüft. Ein physischer
anyOS-Start auf Granite Ridge steht aus.

## Boot und Grenzen der Aktivierung

Der normale Start liest die Hardwareerkennung und die optionalen Dateien.
Die Bootoption `gpu=stage` prüft die Dateiverarbeitung, kopiert die
Nutzbereiche in private RAM-Seiten und gibt diese wieder frei. Im
VM-Protokoll bestätigte der Kernel
`GPU-STAGE amd checks=00000006 image=true staged=true released=true`.
Die Bootoption `gpu=amd` erlaubt bei genau einer passenden PCI-Funktion
die nachfolgenden aktiven Schritte. Der Kernel ändert weder das PCI-Bus-
Mastering noch die IOMMU-Konfiguration. Der Test mit Standard-VGA meldete
`matches=0 active=false` und der Desktop startete.

1. `kernel/src/drivers/gpu/amd_fb/boot.rs` liest die Discovery-Tabelle
   aus dem Video-RAM über MM_INDEX und MM_DATA. Er stellt die vorherigen
   Selektoren auch bei einem Fehler wieder her. Schreibzugriffe auf die
   Nutzdaten sind erst nach erfolgreicher Reservierung möglich.
2. Der aktive Pfad verlangt die Registerbelegung für GC 10.3.6,
   MP0 und MP1 13.0.5, MMHUB 2.4.1 und NBIF 7.3.0. Beide Memory-Controller müssen
   die gleiche GPU-Adresse, UMA-Basis und Größe melden. Alle 16 Kontexte
   beider Hubs müssen frei sein. Als ATOM-ROM kommen die Kopie am
   Anfang des VRAM und der zur PCI-Funktion gehörende ACPI-VFCT-Eintrag
   in Frage. Der Treiber prüft PCI-ID, Länge, Prüfsumme und Tabellen.
   Wenn beide Kopien vorhanden sind, müssen Firmwareversion und
   reservierte Bereiche übereinstimmen.
3. Der Treiber sucht 20 MiB auf einer 16-MiB-Grenze unterhalb des
   Firmware- und Trainingsbereichs. Die unteren 64 MiB bleiben frei.
   Die E820-Karte muss den gesamten Bereich als exklusiv reserviert
   ausweisen. Direkte und über BAR0 adressierte Überschneidungen mit der
   laufenden Anzeige sperren die Aktivierung. Die Reservierung bleibt bei
   jeder unklaren Antwort bis zu einem Neustart bestehen.
4. Über das MP1-Postfach fragt der Treiber Firmwareversion, Treiber-ABI
   und die Freigabe des VCN-Energiemanagements ab. Diese Abfragen ändern
   den Stromzustand der Videoeinheit nicht. Anschließend prüft der
   Kernel den Besitz von Hubs und PSP-Ring erneut.
5. Bei laufendem PSP-Betriebssystem und freiem Kernelring prüft der
   Treiber alle VRAM-Kopien durch Rücklesen. Er richtet den 4-KiB-
   GPCOM-Ring über MP0 ein. Die Befehle LOAD_TOC, SETUP_TMR und
   LOAD_IP_FW laufen nacheinander. Jeder verlangt eine eigene
   Fence-Sequenz und einen erfolgreichen Status. Die geschützte Region
   ist auf 16 MiB begrenzt. Die Adressen der CPU-Hilfspuffer werden
   niemals an die GPU übergeben.
6. Nach erfolgreicher VCN-Authentifizierung legt der Treiber die
   Laufzeitdaten, drei leere 16-KiB-Ringe und die 35 Registerpaare für
   Dynamic Power Gating (DPG) im reservierten VRAM ab. Er bereitet den
   PSP-Auftrag VCN0_RAM getrennt von der laufenden Warteschlange vor.
   Der Start der Video-CPU erfordert noch die Interrupt-Zustellung,
   isolierte GPUVM-Kontexte, den Aufruf von `PowerUpVcn`, den DPG-Start
   und die Aktivierung der Ringe. `PSP_READY` meldet die bestätigte PSP-Kommunikation.
   `VCPU_READY` und die Hardware-Codec-Fähigkeiten bleiben aus.

Die Schritte folgen den von AMD veröffentlichten Beschreibungen für
[ATOM-Reservierungen](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/include/atomfirmware.h),
[VRAM-Zuordnung für APUs](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/gmc_v10_0.c),
[PSP-13-Ringstart](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/psp_v13_0.c)
und [SMU 13.0.5](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/pm/swsmu/smu13/smu_v13_0_5_ppt.c).

## ATOM-ROM und SMU-Postfach

Bei ATOM 2.2 und 2.3 liest der Treiber den [festen Zeiger auf die
Datentabellen](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/atom.h)
bei Headeroffset `0x20`. Die geprüften Header sind 40 und 44 Byte lang.
Die [Größe aus FirmwareInfo 3.4/3.5](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_atomfirmware.c)
bestimmt die [Reservierung am Ende des VRAM](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_ttm.c).
Die Tabelle VRAM_UsageByFirmware 2.1/2.2 muss dazu passen. Nur mit
eindeutig zugeordneter VFCT darf das Nutzdatenfeld der Version 2.1
vollständig leer sein. Eine teilweise ausgefüllte Tabelle oder eine
fremde Treiberreservierung sperrt den Zugriff. Bei 2 GiB UMA und
2048 KiB Firmware-Reservierung ergibt sich ein möglicher Bereich ab
2016 MiB. Der Test `granite_ridge_vfct` in `tests/graphics/gpu_boot.rs`
bestätigte den Offset mit der lokal gelesenen VFCT (44 676 Byte) und
dem enthaltenen ATOM-ROM (44 544 Byte). Der Test verwendet synthetische
Controller-Basisadressen. Erst die unabhängigen Prüfungen aus Schritt 3
erlauben die Nutzung.

Die lokale IP-Erkennung meldet für MP1 die Version 13.0.5 und die
Segmentbasis `0x16000` in DWORDs. Das Treibermodul `vcn/smu.rs`
adressiert die drei [indirekten Register](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_reg_access.c)
über [PCIE_INDEX2 und PCIE_DATA2](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/nbio_v7_2.c)
an BAR5 + `0x38` und `0x3c`. Das MP1-Postfach liegt an den Byteadressen
`0x03b10508` (Befehl), `0x03b10984` (Antwort) und `0x03b10988`
(Argument). Der Treiber kontrolliert den Selektor, die vorherige
Antwort und den letzten Befehl. Er stellt den Selektor wieder her,
solange er ihn noch besitzt. Eine ausbleibende Antwort beendet den
Versuch nach höchstens 500 ms oder 500 000 Abfragen. Der Kernel
wiederholt den Befehl nicht und behält die Reservierung.

Für den [Befehl PowerUpVcn mit Argument 0](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/pm/swsmu/inc/pmfw_if/smu_v13_0_5_ppsmc.h)
müssen die [Treiber-ABI 5](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/pm/swsmu/inc/pmfw_if/smu13_driver_if_v13_0_5.h)
und [VCN-DPM-Bit 36](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/pm/swsmu/inc/pmfw_if/smu_v13_0_5_pmfw.h)
erneut bestätigt werden. Die Bootroutine ruft nur `smu::probe` auf.
`smu::power_up_vcn` wird derzeit ausschließlich im CPU-Test ausgeführt.
Die Freigabe von DPM gibt keine Auskunft darüber, ob die VCPU läuft.

## Gerät und Firmware

- PCI `1002:13c0` identifiziert das unterstützte Format. Die lokale
  IP-Erkennung meldet für UVD/VCN, Hardware-ID 12, Instanz 0,
  Version 3.1.2, Harvest 0 und die drei Segmentbasen in DWORDs
  `7800`, `7e00`, `02403000` (hexadezimal). Diese sysfs-Einzelwerte
  waren lesbar. Die Binärtabelle selbst war über sysfs nicht verfügbar.
- `discovery::parse` erwartet eine unveränderliche Kopie der AMD-Tabelle
  ab Signatur `28211407`. Die Standardposition ist 64 KiB vor dem Ende
  des tatsächlich konfigurierten VRAM, die Kopie umfasst 10 KiB. Der
  Gerätebesitzer muss den Bereich verifizieren. Das Ende eines PCI-BARs
  oder des GOP-Bildspeichers reicht dafür nicht aus. Auf manchen Systemen
  bezeichnet der PSP oder ACPI einen separaten Speicherbereich.
  Der Parser unterstützt einen Die, Instanz 0, 32- und 64-Bit-Einträge,
  prüft Summen, IPDS und HARV sowie die H.264-Sperre im optionalen
  VCN-Info-Block. Das Revisionsbit 7 sperrt das Kodieren. Die
  Segmentbasen müssen vor jeder Verwendung gegen die Registerbelegung
  des konkreten Geräts geprüft werden.
- Beide vollständigen Originaldateien werden vor der Verwendung per
  SHA-256 gegen die Fingerabdrücke aus `scripts/stage-gpu-firmware.py`
  geprüft. Für den PSP wird zusätzlich
  `/System/Drivers/amdgpu/psp_13_0_5_toc.bin` benötigt. Die Datei enthält
  1792 Bytes, davon 1536 Bytes signierter Nutzbereich. Das CRC-Feld der
  TOC-Version 7 weicht vom CRC32 des Nutzbereichs ab. Die Prüfung umfasst
  dort die komplette Datei einschließlich Header per SHA-256.
- `firmware::parse` erwartet die entpackte Datei
  `/System/Drivers/amdgpu/vcn_3_1_2.bin`. Das getestete Original hat
  572368 Bytes, davon 572112 Bytes signierter Nutzbereich ab Offset 256,
  CRC32 `b9b903c4`, Version `0412100e`, Encoder 1.33. Der Treiber
  verwendet die Firmware-Schnittstelle 1.30. Die Variante wird zusätzlich
  anhand der beobachteten Kennung im Paket geprüft. Andere
  Firmwaregenerationen können eine erneute Prüfung erfordern. CRC32
  erkennt Beschädigungen. Die Authentifizierung übernimmt der PSP.
  Im Repository ist keine Firmware enthalten.
- `Image::prepare` setzt den echten Chip und die ermittelte IP voraus.
  Das Versionsfeld von `Device` enthält für diesen Schritt die Version
  des vorgesehenen Images. Der Aufrufer reserviert getrennte kernelinterne
  GPU-Mappings für Staging, Befehlsseite, Fence-Seite und Laufzeitspeicher
  außerhalb der vom PSP bereitgestellten Trusted Memory Region (TMR).
  Der Aufruf kopiert den vollständigen signierten Bereich und erzeugt
  einen GPCOM-Auftrag LOAD_IP_FW (6), Typ VCN (13), samt Ringframe.
  Der Gerätebesitzer muss Schreibzugriffe synchronisieren, den Auftrag
  über den initialisierten PSP unter dessen Sperre einreichen und den
  Fence abwarten. Bei Timeout alle betroffenen Mappings halten.
- `Prepared::finish` prüft Sequenznummer, Auftrag, Status und Lage der
  Firmware in der TMR. Für die Referenzdatei ist Cache 0 573440 Bytes
  groß. Cache 1 und 2 verwenden 128 KiB Stack und 512 KiB Kontext.
  Die separate 4-KiB-Seite für den Austausch mit der Firmware enthält
  die VCN3-Flags und SMU-Interface 2. Alle VCPU-Offsets sind beim
  PSP-Ladeweg null. Anschließend muss der Gerätebesitzer Stromversorgung,
  Takt, VCPU-Start, Firmwarebestätigung und Ringstart kontrollieren.
  Das Modul enthält keinen direkten Firmwarestart unter Umgehung des PSP.

Die Implementierung orientiert sich an AMDs
[Discovery-Layout](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/include/discovery.h),
[Auswertung der Tabellen](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_discovery.c),
[Firmware-Header](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_ucode.h),
[PSP-Format](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/psp_gfx_if.h),
[PSP-GPCOM-Übergabe](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/amdgpu_psp.c)
und [VCN3-Fenstern und Ringbetrieb](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/vcn_v3_0.c).

## Kodierung und Warteschlange

`ring::Native<L: Lease>` implementiert `Queue`. Jede Sitzung benötigt
einen leeren, exklusiven Encoderring und einen festen VMID 1 bis 15 mit
gültigen, isolierten Seitentabellen und bereits geleertem GPU-TLB.
Die erste 4-KiB-Seite des Clientbereichs enthält den indirekten
Befehlspuffer (IB). Danach folgen Sitzung, Rückmeldung, RGB-Eingabe,
zwei rekonstruierte Referenzbilder und Ausgabepuffer. Der Fence liegt
im systemweiten Adressraum des Rings. Pro Auftrag gehen 64 DWORDs an
den Ring. Die Lease liefert kohärente Puffer, aktuelle Lese- und
Schreibpositionen, die echte Doorbell und eine monotone Zeitquelle.
Sie muss den Speicher nach Fehlern bis zum Stillstand der DMA halten.
Die Kernel-Schnittstelle akzeptiert ausschließlich Bilddaten und Maße.

Der Desktop kommt als XRGB8888 mit Zeilenlänge in Pixeln. Breite und Höhe
sind vorab auf 16 zu runden. Der unterstützte Bereich beträgt 128×128
bis 4096×2160. VCN erledigt die Farbumwandlung nach BT.709 4:2:0.
Der Treiber erzeugt H.264 Constrained Baseline mit CAVLC, QP 26,
einer Referenz, ohne B-Bilder, mit IDR zu Beginn, spätestens nach
120 Bildern und bei Anforderung. Die SPS und PPS stehen vor jedem IDR.
Der Treiber prüft Rückmeldungs-ID, Status, Datenlänge und NAL-Typ.
Die Farbprüfung des Tests vergleicht ein bewegtes Quadrat und vier
Farbflächen mit den erwarteten Werten.

Die VCN-Firmwarepakete folgen AMDs
[Befehlsnummern in Mesa](https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/amd/common/ac_vcn_enc.c),
[VCN3-Format](https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/gallium/drivers/radeonsi/mm/radeon_vcn_enc_3_0.c)
und [Paketfolge](https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/gallium/drivers/radeonsi/mm/radeon_vcn_enc_1_2.c).
Die äußeren [IB- und Fence-Befehle](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/amd/amdgpu/vcn_v2_0.c)
sind von der Firmware-Paketfolge getrennt.

## Reproduktion

Vom Repository-Stamm aus laufen 18 reine CPU-Tests. Zwei weitere
Tests lesen die lokalen Originaldateien. Der VCN-Test liest das
entpackte Image von stdin. Der PSP-Test liest beide Pakete aus
`/lib/firmware/amdgpu` über `zstd`. Die Tests prüfen unter anderem
Fehler in den ROM-Angaben, fremde Reservierungen, Befehlsfolge,
Rückmeldungen, Timeout, TMR-Grenzen, DPG-Register und Ringgrößen.
Sie greifen auf keine GPU zu.

```sh
set -euo pipefail
d=$(mktemp -d "$PWD/build/vcn-XXXXXX")
rustc +stable --edition 2021 -O --test tests/graphics/amd_vcn.rs -o "$d/tests"
"$d/tests" --test-threads 1 >"$d/offline.log" 2>&1
(zstd -dc /lib/firmware/amdgpu/vcn_3_1_2.bin.zst |
  "$d/tests" --ignored --test-threads 1 --nocapture) >"$d/firmware.log" 2>&1
cat "$d/offline.log" "$d/firmware.log"
```

Der optionale Linux-Test setzt libdrm-amdgpu mit Entwicklungsdateien,
Rust, Python 3, FFmpeg und Lese-/Schreibzugriff auf den ausgewählten
Renderknoten voraus. Er nutzt zwei private Puffer und einen eigenen
DRM-Kontext. Linux übernimmt nur in diesem Test die Geräteinitialisierung,
Speicherabbildung, Ringzustellung und Fences. Den Renderknoten passend
zur lokalen GPU wählen. Der Test prüft Hardware-ID, IP und Ring vorab.

```sh
set -euo pipefail
d=$(mktemp -d "$PWD/build/vcn-hw-XXXXXX")
node=/dev/dri/renderD129
cc -std=c99 -D_POSIX_C_SOURCE=200809L -O2 -Wall -Wextra -Werror \
  $(pkg-config --cflags libdrm_amdgpu) -c tests/graphics/amd_vcn/host.c -o "$d/host.o"
rustc +stable --edition 2021 -O tests/graphics/amd_vcn/host.rs \
  -C link-arg="$d/host.o" -C link-arg=-ldrm_amdgpu -o "$d/host"
"$d/host" "$node" "$d/small.h264" >"$d/small.log" 2>&1
python3 tests/graphics/amd_vcn/verify.py "$d/small.h264" >>"$d/small.log" 2>&1
"$d/host" "$node" "$d/hd.h264" hd >"$d/hd.log" 2>&1
python3 tests/graphics/amd_vcn/verify.py "$d/hd.h264" >>"$d/hd.log" 2>&1
cat "$d/small.log" "$d/hd.log"
```

Zwei Durchläufe produzierten jeweils bytegleiche Bitströme. FFmpeg
bestätigte je sechs Bilder I P P I P P. Bei 640×368 wurden 1320 und
bei 1920×1088 weitere 11880 Farbpunkte geprüft. Die größte Abweichung
pro Farbkanal lag bei 3 von 255. Die Messzeit pro HD-Bild einschließlich
Kopie und Warten auf die GPU lag für diese einfachen Muster in beiden
Läufen zusammen bei 3,76 bis 5,48 ms. Die tatsächliche RDP-Latenz unter
anyOS ist noch offen.

## Derselbe Bildinhalt unter anyOS und im Linux-Gerätetest

`gpuinfo --encode /tmp/native.h264` prüft unter anyOS die lokale
Hardware-Schnittstelle mit 66 synthetischen Bildern bei 640 × 368. Der
Dateiname muss frei sein. Die Ausgabe enthält keine Desktopinhalte.
Das zweite Schlüsselbild ist Bild 34. Ohne verfügbare Hardware endet
der Befehl mit Status 1 vor der Dateierstellung. Für die unabhängige
Prüfung einer AMD-Ausgabe die Datei anschließend mit
`python3 tests/graphics/amd_vcn/verify.py native.h264 wrap` dekodieren.

Der Test mit der echten Radeon verwendet denselben [Mustererzeuger](../../bin/gpuinfo/src/pattern.rs)
und den oben gebauten Linux-Testtransport.

```sh
"$d/host" "$node" "$d/wrap.h264" wrap >"$d/wrap.log" 2>&1
python3 tests/graphics/amd_vcn/verify.py "$d/wrap.h264" wrap >>"$d/wrap.log" 2>&1
cat "$d/wrap.log"
```

Der lokale Linux-Test dekodierte alle 66 Bilder in Folge mit zwei
Schlüsselbildern. Bei 14 520 RGB-Proben lag die größte Abweichung
bei vier von 255 Stufen. Die anyOS-VM ohne Video-Engine bestätigte
die erwartete Ablehnung. Ein positiver Test mit der anyOS-eigenen
Geräteinitialisierung steht noch aus.
