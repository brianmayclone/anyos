# Regressionstests für anyOS auf x86-64

## Bauen und starten

Die [Bauanleitung](README.md#build-and-boot) beschreibt Toolchain, CoreFS,
Firmware und die Befehle für UEFI und BIOS. Starte nach Änderungen ein
frisches System mit dem neu gebauten Abbild. Nutze für jeden Gast einen
eigenen Snapshot. Die [Testanleitung](../tests/compat/README.md) beschreibt
die Abhängigkeiten und benötigten Testdaten.

Halte für jeden Lauf die Git-Revision, den Bootmodus, die Zahl der vCPUs,
den Arbeitsspeicher, den Grafiktreiber und die Auflösung fest. Trenne
Messungen unter Last von solchen auf einem ruhenden System.

## Hosttests

Diese Tests laufen im Projektverzeichnis ohne Gast. Ein Fehler stoppt die
Schleife. Das Protokoll des jeweiligen Tests enthält auch Compilerfehler.

```bash
(
  set -e
  out=$(mktemp -d)
  echo "$out"
  for test in numa thread_cleanup signal_return program_break ahci_polled \
      anyui_controls anyui_damage anyui_queue graphics/video_clock \
      graphics/virgl_commands graphics/gpu_surface
  do
    log="$out/${test##*/}.log"
    rustc --edition 2021 -O --test "tests/$test.rs" -o "$out/check" > "$log" 2>&1
    "$out/check" >> "$log" 2>&1
    grep 'test result' "$log"
  done
)
```

## Desktop und Grafik

Prüfe [Darstellung und Skalierung](ui-review.md) bei einem frischen Start
und nach einer Änderung im laufenden Betrieb. Der [Grafikleitfaden](../tests/graphics/README.md#gpu-contexts-readback-and-fullscreen)
beschreibt die Voraussetzungen für VirGL. Führe die Tests einzeln aus.

```bash
python3 tests/browser/guest_paint.py
xvfb-run -a python3 tests/browser/guest_paint.py --virgl
python3 tests/graphics/video.py --size 1920x1080 --frames 120 --max-dropped 2
```

### Speedometer 3.1

Für [Surf](surf.md#checking-a-guest-run) gehören die Ergebnisseite und
das serielle Protokoll zum selben Lauf. Prüfe, ob der Lauf vollständig war.
Vergleiche Ergebnisse nur bei gleicher Fenstergröße und Gastkonfiguration.

## Kernel und Anwendungen

Die [Scheduler-Tests](scheduler-power-management.md#regression-checks)
prüfen CPU-Zuordnung und Aufwecklatenz. Für weitere Gasttests wähle den
passenden Befehl. Die große SMP-Konfiguration benötigt entsprechend viele
Hostressourcen. Der letzte Befehl behält das Testabbild auf der Platte.

```bash
python3 tests/smp64.py
python3 tests/smp64.py --case large
python3 tests/compat/fault_exit.py --cycles 5
python3 tests/compat/run.py --swap-recovery
python3 tests/compat/run.py --tools --self-host image --keep-image
```

Für Programme ist jeweils eine konkrete Aufgabe ausschlaggebend.
Die [Kompatibilitätsliste](app-compatibility.md#updating-this-page) trennt
Installation und Nutzbarkeit.
