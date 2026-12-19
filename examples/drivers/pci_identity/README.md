# Externer PCI-Treiber mit anyOS und LXE

Dieses Beispiel identifiziert QEMUs virtuelles Gerät `pci-testdev`. Es liest
ausschließlich die PCI-Kennung. Der Treiber schaltet keine Interrupts oder
DMA ein und schreibt keine Register. Das Paket wird nur auf Testabbildern
installiert.

## Vom Gerätehinweis zum Quelltext

1. Im Gast meldet `ai devices` die fehlende Gerätekennung `1b36:0005` bei
   Klasse `00:ff`. [Assistant](../../../docs/ai-inferenz.md#treiberhinweise-und-freigabe)
   kann daraus mit einem eingerichteten Modell einen Textvorschlag erstellen.
2. Prüfe Kennung, Revision, Klasse und den geplanten Registerzugriff gegen
   die Gerätedokumentation. Ein Textvorschlag enthält weder eine geprüfte
   Implementierung noch einen Freigabenachweis. Die Testskripte lesen
   keine Modellantworten und führen sie auch nicht aus.
3. Das von Hand geschriebene Beispiel definiert die PCI-Regel in
   [Info.conf](Info.conf). [main.rs](src/main.rs) prüft in `init` die
   ABI, die gemeldeten IDs und die Werte im PCI-Konfigurationsraum.
   Es verwendet die [C-Schnittstelle des Kernels](../../../kernel/src/drivers/kdrv/abi.rs).
   Ein Fehler beendet die Initialisierung vor der Veröffentlichung.
4. Die [Gastprüfung](../../../tests/drivers/run.py) testet gezielt
   Ablehnung, erneutes Binden und das Lesen im Benutzerprozess. Die
   Installation auf echten Systemen bleibt eine getrennte Entscheidung.
   Geladene Module laufen in Ring 0. Die Formatprüfung ist keine Isolation.

## Bauen und prüfen

Die Befehle starten im Wurzelverzeichnis des Projekts. Vorausgesetzt sind
das x86-64-Buildsystem von anyOS, die [Rust-Toolchain mit rust-src](../../../tests/compat/README.md),
ein C-Compiler und lokal verfügbare Cargo-Abhängigkeiten. Für die
Gastprüfung werden außerdem KVM, QEMU, OVMF, Clang und LLD benötigt.

```bash
export RUSTUP_TOOLCHAIN=nightly-2026-06-11
bash examples/drivers/pci_identity/build.sh
rustc --edition 2021 --test tests/drivers/image.rs -o build/kdrv-image-tests
build/kdrv-image-tests
ninja -C build image
python3 tests/drivers/run.py
```

Das Skript `build.sh` erzeugt `build/examples/pci-identity/Identity.ddv` mit
`Info.conf` und `driver.kdrv`. Der Gasttest baut in einem eigenen Ordner
unter `build/kdrv-*`. Er verändert das normale Systemabbild nicht. Auf
beiden Testplatten liegen derselbe Kernel und dieselbe geprüfte Binärdatei.
Alle Gastsitzungen laufen ohne Netzwerkkarte.

| Prüfung | Beobachtung |
|---|---|
| Unpassende PCI-Regel | Das Paket wird übersprungen. Für beide baugleichen Geräte gibt es zusammen einen Hinweis. |
| Falsche ABI | Der Loader weist das Paket vor dem Laden ab. |
| Probe gibt den Fehlerwert −2 zurück | Der Loader gibt die Modulseiten und den Adressbereich frei. Der nächste Versuch kann wieder die erste Adresse verwenden. |
| Passende Kennung | Zwei getrennte Instanzen an verschiedenen Adressen registrieren `/dev/sensor0` und `/dev/sensor1`. Ein weiteres passendes Paket bleibt inaktiv. |
| Lesen aus dem Benutzerprozess | [pci_read.c](../../../tests/drivers/pci_read.c) prüft Kennung und Steckplätze in der Reihenfolge 10 → 11 → 10, jeweils hexadezimal. Der Gerätehinweis entfällt. |

Ein Lesezugriff ab Offset null ergibt acht Bytes. Die ersten vier enthalten
Hersteller-ID und Geräte-ID als zwei Little-Endian-Werte. Danach folgen
Bus, Steckplatz, Funktion und ein reserviertes Nullbyte. Der Treiber liest
bei jedem Aufruf die PCI-Kennung des jeweiligen Geräts neu.

## Den Treiber in anyOS über LXE bauen

Mit einer vorhandenen, abgeschlossenen
[LXE-Selbstbauinstallation](../../../tests/compat/README.md) lässt sich
derselbe Test um einen zweiten Build im Gast ergänzen. Benötigt wird die
beim Selbstbau mit `--keep-image` erhaltene `guest.img` mit Debian und
`/opt/selfhost`. Setze `LXE_IMAGE` auf den Pfad zu dieser Datei.
Weitere 12 GiB freier Speicher reichen für die Kopie.

```bash
python3 tests/drivers/run.py --lxe-image "$LXE_IMAGE"
```

Das Skript kopiert das Abbild in einen temporären Ordner und aktualisiert dort gezielt
Quellen und Kernel. Unter LXE laufen der Compiler, der Linker und das aus
den aktuellen C-Quellen neu gebaute `anyelf` offline. Der Test vergleicht
die im Gast gemeldeten SHA-256-Werte beider Paketdateien mit dem Host-Build.
Der Ladetest verwendet das auf dem Host gebaute Paket. Das LXE-Ergebnis
bleibt im temporären Gast.

## Format und Grenzen

Das Beispiel verwendet KDRV-Format 2 und die Aufruf-ABI 2 auf x86-64.
Der [Linker](link.ld) lässt die erste Seite für den Dateikopf frei. Der
Konverter `anyelf kdrv --relative-exports --abi 2` prüft die Relokationseinträge
aus `--emit-relocs`. Neben PC-relativen Bezügen werden nur die sechs
Zeiger in `DRIVER_EXPORTS` unterstützt. Der Loader verschiebt diese Zeiger
um die Ladebasis. Andere absolute Datenverweise, dynamische Importe und
eine allgemeine GOT-Auflösung gehören nicht zum Format.

Bei fehlgeschlagener Initialisierung muss der Treiber eigene, außerhalb des
Modulabbilds erworbene Ressourcen vor der Rückgabe freigeben. Dieses
Beispiel prüft die monotone Uhr, fordert eine DMA32-Seite an, prüft deren Bereich und Nullfüllung und gibt sie vor der Rückkehr frei. Der Test deckt weder Hotplug
noch Entladen, DMA oder den Betrieb auf physischen Geräten ab.
