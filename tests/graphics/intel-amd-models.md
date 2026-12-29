# Ältere Intel- und AMD-Modellproben in x86-64-Gästen

Die Versionen stammen jeweils aus der Kernelmeldung desselben Gasts wie
die PCI-Kennung und das Ergebnis. Die Proben betreffen nachgebildete
Geräte. Sie belegen weder 3D-Betrieb noch die Funktion einer echten Karte.

## Intel HD Graphics 530 (8086:191B, #1966)

Unter anyOS 0.5.6802 erkannte i915 1.6.0 das
[Skylake-Modell](../drivers/intel_gpu.py). Der Füll- und Kopiertest
meldete unter 1.048.576 Wörtern keinen Fehler. Der
[Testclient](../drivers/gpu_client.c) meldete nach 400 Runden
0 KiB Verlust und abschließend `CLIENT PASS 0`. Die DMC-Firmware fehlte.
Der Treiber schaltete die Energieverwaltung zur Laufzeit ab.

Diese Messung betrifft weder die Helligkeitsregelung noch das reale Gerät
mit der abweichenden Kennung 8086:1912.

Unter anyOS 0.6.8915 bestand dasselbe Modell alle neun Fälle von
[`intel_boot.py`](../drivers/intel_boot.py). In [`desktop_copy.py`](../drivers/desktop_copy.py)
mit `--sizes` wich ohne Fehler und nach jedem Wechsel der Auflösung kein
Bildpunkt ab. Eine von Anfang an hängende Karte (`hang`) ersetzte der Prozessor.

Fiel die Karte in der Sitzung aus (`lose`), scheiterte der Test zunächst: Der
Desktop übernahm keine neue Auflösung, bei 1920 × 1200 blieben unten 120
Zeilen schwarz. Er stand bei drei von vier Wechseln etwa eine Sekunde. Mit der
Korrektur in Kernel und Compositor füllt er jede Größe aus und wartet nur
einmal auf die Karte. Ob dabei jeder Bildpunkt stimmt, prüft der Test nach dem
Wechsel nicht, weil das Modell den neuen Bildspeicher nicht kennt.

## AMD Navi 21 (1002:73BF, #2182)

Die Gäste meldeten Sienna Cichlid. Aus der PCI-Kennung allein lässt sich
keine einzelne Verkaufsvariante der Radeon RX 6000 ableiten.

| anyOS | Versuch | Ergebnis |
| --- | --- | --- |
| 0.5.7408 | [Speicherzugriffe](../drivers/amd_client.c) mit amdgpu 3.61.0 | Der Client las für die DMA-Ringe die Bitmaske `0x3`. Füllen und Rückkopieren lieferten keine falschen Wörter. Der Client meldete `CLIENT PASS 0`. |
| 0.5.7694 | [Anzeige](../drivers/amd_boot.py) mit amdgpu 3.61.0 | DP-1 meldete 1920 × 1080 und Ergebnis 0. Das Einrichten des Writeback-Anschlusses schlug fehl. |
| 0.5.7776 | [Startmenü](../drivers/amd_start.py) mit angepasstem Testmodul | amdgpu 3.61.0 übernahm den Desktop auf DP-1. Das Kartenmodell bestätigte 1920 × 1080. |
| 0.5.7776 | Dieselbe Startwahl mit unverändertem Auslieferungsmodul | amdgpu lieferte kein Desktopbild. Der Gast nutzte Bochs/QEMU VGA und erreichte den Benutzerraum. Beim folgenden Normalstart blieb die AMD-Testwahl aus. |

Der Menütest passt für den Modelllauf Modul und Firmware an. Die beiden
Ergebnisse unter 0.5.7776 gelten jeweils nur für den genannten Aufbau.

## Intel Comet Lake (8086:9B41, #1958)

Der [Starttest](../drivers/intel_boot.py) lief unter anyOS 0.5.7408
in getrennten VM-Starts. Bei beiden Panelstarts (`module` und
`module-lit`) meldete i915 1.6.0 einen Desktop mit 1920 × 1080 und
jeweils null Fehler bei 1.048.576 geprüften Wörtern. Die DMC-Firmware
fehlte, die Energieverwaltung zur Laufzeit blieb aus.

- Bei simuliertem Stillstand der Recheneinheiten meldete i915 einen
  Initialisierungsfehler für GT0. Der Desktop startete dennoch über i915.
- Bei verschwundener Karte oder stummem Panel übernahm Bochs/QEMU VGA.
- Beim absichtlich ausgelösten Modulabsturz protokollierte der Gast einen
  ungültigen Maschinenbefehl und einen Seitenfehler. Erst der anschließende
  Normalstart belegt den Start des Benutzerraums über Bochs/QEMU VGA.

Diese Läufe erfolgten vor der Auslieferung von `i915.mod` in 0.6.7867.
Das mitgelieferte Modul bleibt beim normalen Start ausgeschaltet.

## Bildvergleich und verspäteter Start von i915 (#1958)

Für zwei Modelle liegen zu jedem Start sowohl das Gastprotokoll als
auch die Ausgabe des Kartenmodells vor. Beide Gäste meldeten i915 1.6.0.

| PCI-Kennung | anyOS | eDP-1, Panel zunächst aus | eDP-1, Panel bereits an | DP-1 |
| --- | --- | --- | --- | --- |
| 8086:191B | 0.5.7629 | 80 % Helligkeit | 40 % Helligkeit | 1920 × 1080 |
| 8086:9B41 | 0.5.7408 | 80 % Helligkeit | 40 % Helligkeit | 1920 × 1080 |

In allen sechs Läufen mit 1920 × 1080 meldete der
[Bildvergleich](../drivers/desktop_frame.py) null abweichende Pixel von
2.073.600. Er vergleicht den Bildspeicher des Modells mit dem fertigen
Desktopbild. Der separate Füll- und Kopiertest meldete jeweils null
falsche Wörter von 1.048.576. Die beiden Panelstarts für 8086:9B41 sind
dieselben wie im Abschnitt zu Comet Lake.

Bei beiden Modellen zeigte sich in den [Fehlerfällen](../drivers/intel_boot.py)
der Unterschied zwischen einem sichtbaren Desktop und einer erfolgreichen
Kopie durch die Karte. Bei blockiertem GT0 meldete der Gast einen Desktop
über i915, das Modell aber keine Kopie durch die Karte. Bei verspäteter
Initialisierung blieb der Desktop auf Bochs/QEMU VGA. Für diese Fälle
liegt kein erfolgreicher Pixelvergleich vor.

### Frühere Anzeigeproben mit 8086:9B41

Unter anyOS 0.4.4465 meldete i915 1.6.0 in zwei getrennten Gästen einen
Desktop auf eDP-1 beziehungsweise DP-1. Beide Kopiertests meldeten null
falsche Wörter von 1.048.576. Ein nicht antwortendes internes Panel und
ein Start ohne erkannten Bildschirm führten jeweils zu Bochs/QEMU VGA.
Für diese vier Läufe ist kein Vergleich aller Bildpunkte belegt.
