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
