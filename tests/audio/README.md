# Audiowiedergabe unter anyOS x86-64

Der Offline-Test startet den regulären Desktop per KVM, meldet sich an und
führt zweimal `play` im Terminal aus. Die WAV-Dateien liegen auf einer
separaten, schreibgeschützten ISO. Das Betriebssystem läuft mit einem
temporären QEMU-Snapshot, Standard-VGA und ohne Netzwerk. QEMU schreibt
den Ausgang der emulierten Karte in eine WAV-Datei. Der Test greift weder
auf den Lautsprecher noch auf ein Mikrofon des Hosts zu.

Voraussetzungen sind ein aktuelles anyOS-UEFI-Image mit der üblichen
Testanmeldung, KVM, OVMF, QEMU, xorriso und Python 3 mit Pillow.
Bei Bedarf lassen sich mit `--ovmf` und `--qemu` andere Pfade angeben.

```sh
python3 tests/audio/playback.py --image build/anyos-uefi.img
rustc --edition 2021 --test tests/audio/wav.rs -o build/audio-wav-test
build/audio-wav-test
```

Der erste Aufruf testet nacheinander AC’97, Intel HDA Output und ICH9 HDA
Duplex. Mit `--card ac97`, `--card hda` oder `--card ich9` lässt sich ein
Gerät auswählen. Das ausgegebene Verzeichnis enthält serielle Logs,
QEMU-Logs und die tatsächlichen PCM-Aufnahmen. Meldungen über fehlende
AC’97-Eingänge sind bei der reinen WAV-Ausgabe zu erwarten.

## Messung

Jeder Gast spielt zuerst 1,8 Sekunden Stereo mit 48 kHz und 16 Bit ab.
Die Nutzdaten von 345.600 Bytes erzwingen mehrere Umläufe des DMA-Rings.
Alle 600 ms wechseln beide Frequenzen. Danach spielt derselbe Gast
400 ms Mono mit 22.050 Hz und 8 Bit ab. Dadurch werden der Neustart der
Soundkarte sowie die Interpolation auf 48 kHz und beide Kanäle geprüft.
Der Test analysiert pro Kanal 10-ms-Fenster und verlangt mindestens 94 %
der Energie in der jeweiligen erwarteten Frequenz, die richtige Reihenfolge,
höchstens 20 ms Abweichung pro Abschnitt, keine Übersteuerung und beide
erfolgreichen Wiedergabeenden. Nicht ausgerichtete Fenster können an
einem Übergang bis zu 10 ms verlieren.

| Gerät im x86-64-Gast mit 4 vCPU und 2 GiB | 400/800 Hz | 600/1000 Hz | 1200/500 Hz | 900/900 Hz |
|---|---:|---:|---:|---:|
| AC’97 vor der Korrektur | 0 ms | 0 ms | 430 ms | 370 ms |
| Intel HDA Output vor der Korrektur | keine Codec-Erkennung | – | – | – |
| AC’97 | 600 ms | 600 ms | 600 ms | 390 ms |
| Intel HDA Output | 600 ms | 600 ms | 600 ms | 390 ms |
| ICH9 HDA Duplex | 600 ms | 600 ms | 600 ms | 390 ms |

## Treiberverhalten und Grenzen

`audio_write` nimmt nur ganze 4-Byte-Stereoframes an. Der Rückgabewert
ist die Zahl der übernommenen Bytes. Bei vollem Ring gibt der Kernel
sofort null zurück. `play_wav` wartet im Benutzerprozess auf Platz und
liefert den Rest nach. Für natives Stereo entfällt der zusätzliche
Konvertierungspuffer. Die Umwandlung anderer PCM-Formate verwendet
höchstens 16 KiB Zwischenspeicher mit durchgehender Abtastphase.
`play` liest die Eingabedatei weiterhin vollständig in den Speicher.

AC’97 verwendet den aktuellen Deskriptor und das Ende der gültigen Liste.
HDA arbeitet mit einer festen zyklischen Liste und der Hardwareposition
LPIB. Beide Treiber leeren am Ende die Ausgabe mit einem kurzen
Stille-Nachlauf. Die Statusabfrage arbeitet auch bei verspätetem IRQ.
Die Ausgabetests belegen die gemessenen emulierten Geräte. Physische
Codecs, insbesondere abweichende Pin-Zuordnungen und Verstärker, sind
ungeprüft. Aufnahme, eine Mischung mehrerer Anwendungen, Audio in
Videodateien und USB-Audio sind mit diesem Test nicht abgedeckt.
Der USB-Code enthält bisher keinen isochronen PCM-Versand.
