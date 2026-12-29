# Audiowiedergabe unter anyOS x86-64

Der Offline-Test startet den regulären Desktop per KVM, meldet sich an und
führt `play` im Terminal aus. Die WAV-Dateien liegen auf einer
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

Der erste Aufruf testet nacheinander USB Audio, AC’97, Intel HDA Output und ICH9 HDA
Duplex. Mit `--card usb`, `--card ac97`, `--card hda` oder `--card ich9` lässt sich ein
Gerät auswählen. Das ausgegebene Verzeichnis enthält serielle Logs,
QEMU-Logs und die tatsächlichen PCM-Aufnahmen. Meldungen über fehlende
AC’97-Eingänge sind bei der reinen WAV-Ausgabe zu erwarten.

## WAV mit 24 Bit über den Codec

Der einfache WAV-Leser unterstützt PCM mit 8 oder 16 Bit. Bei 24 Bit
muss `play` vor der ersten Ausgabe an den Codec abgeben. Bei einem
Ausgabefehler nach Teilannahme darf die Wiedergabe nicht neu beginnen.
Diesen Fehlerfall prüft der Hosttest in `wav.rs`.

```sh
python3 tests/audio/pcm24.py --build build/common-base/current --nvme --output build/pcm24
```

Der Gasttest braucht ein neues Ausgabeverzeichnis. Mit `--player DATEI`
ersetzt er nur im privaten Overlay das installierte `play`. Die Quelle
enthält eine Sekunde Stereo mit 750 Hz bei 48 kHz. Die Aufnahme muss auf
beiden Kanälen übereinstimmen und 750 steigende Nulldurchgänge im Abstand
von je 64 Frames enthalten. Ab dem ersten Durchgang müssen mindestens
48.000 Frames vorliegen. Jede der 749 weiteren Perioden muss an jedem
Abtastpunkt bis auf vier Stufen der 16-Bit-Ausgabe mit der ersten
übereinstimmen. Vor und nach dem Ton sind nur Nullframes erlaubt.

Mit `python3 tests/audio/test_pcm24.py` lassen sich die Grenzen ohne VM
prüfen. Ein um 24 Frames gekürzter Ton muss auch dann durchfallen, wenn
angehängte Stille die ursprüngliche Länge wiederherstellt.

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
| USB Audio 1.0 nach erneutem Anschluss | 600 ms | 600 ms | 600 ms | 400 ms |
| USB Audio 2.0 mit Taktwechsel | 600 ms | 600 ms | 600 ms | 400 ms |

## HDA-Uhr und DMA-Position

Für Offline-Aufnahmen gibt die WAV-Ausgabe den Takt vor. Der HDA-Codec
fordert in diesem Modus Daten an, wenn die Ausgabe Platz hat. Der Gast
programmiert weiterhin seinen regulären HDA-Controller, die Deskriptoren
und den DMA-Ring. Die Einstellung gilt nur für die WAV-Tests. Der Kernel
und der normale VM-Start bleiben unverändert.

```sh
python3 tests/audio/test_playback.py
python3 tests/audio/playback.py --image build/anyos-uefi.img --card hda --trace-hda
python3 tests/audio/playback.py --image build/anyos-uefi.img --card ich9 --trace-hda
```

Mit `--trace-hda` zeichnet QEMU zusätzlich die LPIB-Registerzugriffe und
Codec-Überläufe auf. Die DMA-Zahl ist die beobachtete Untergrenze je
abgeschlossenem Stream, einschließlich der Stille beim Leeren des Rings.
Der Test vergleicht außerdem jedes Stereopaar nach den ersten 10 ms eines
Abschnitts mit dem Paar genau 480 Frames zuvor. Die sechs Frequenzen
wiederholen sich nach 10 ms. Der Vergleich lässt vier Quantisierungsstufen
Rundungsabweichung zu. Die bisherige Zeittoleranz von 20 ms gilt weiterhin.

### Kontrollmessung zu [#963](https://github.com/brianmayclone/anyos/issues/963)

QEMU 10.2.1, KVM, vier vCPU, 2 GiB RAM, Basis `56a54035ddea` und derselbe
private Kernel in einem frischen temporären Snapshot für jeden Lauf.

| Karte und Taktgeber | Stereoabschnitte in ms | Mono in ms | LPIB in Bytes | Überläufe | Abweichende Stereopaare |
| --- | --- | ---: | --- | ---: | ---: |
| Intel HDA, WAV | 600 / 600 / 600 | 390 | 357376 / 87040 | 0 | 0 |
| ICH9 Duplex, WAV | 600 / 600 / 600 | 390 | 357376 / 87808 | 0 | 0 |
| Intel HDA, separater Codec-Timer | 540 / 540 / 500 | 390 | 356804 / 86196 | 4 | 7137 |

Die letzte Zeile lässt sich mit folgender Diagnose wiederholen. Auf
QEMU 10.2.1 kann sie mit einem Messfehler enden. Der Test meldet ihn
weiterhin als Fehler.

```sh
python3 tests/audio/playback.py --image build/anyos-uefi.img --card hda --trace-hda --hda-clock codec
```

Beim unabhängigen Timer verwirft der
[QEMU-Codec](https://github.com/qemu/qemu/blob/v10.2.1/hw/audio/hda-codec.c#L335-L366)
bei vollem Puffer jeweils 8192 bereits übertragene Bytes. Das entspricht
42,67 ms bei 48 kHz, Stereo und 16 Bit. Vier Überläufe erklären rund
171 ms Verlust. Die Spektralanalyse zählt nur reine 10-ms-Fenster, daher
können zusätzlich Fenster an den Sprungstellen ausfallen. Die
[DMA-Position](https://github.com/qemu/qemu/blob/v10.2.1/hw/audio/intel-hda.c#L418-L455)
ist zu diesem Zeitpunkt bereits vorgerückt. Die Kontrollmessung mit AC’97
ergab 600 / 600 / 600 / 390 ms. Die Ergebnisse beziehen sich auf die
emulierte Wiedergabe mit WAV-Ausgabe.

## USB Audio an xHCI

Der UAC1-Test trennt den ersten virtuellen Lautsprecher während der Ausgabe.
Der erste Aufruf von `play` muss enden, und ein weiterer Versuch muss das
fehlende Gerät erkennen. Danach verbindet der Test einen neuen Lautsprecher
am selben Port. Erst dieser zweite Lautsprecher schreibt in die WAV-Datei.
Die Spektralanalyse prüft damit auch, ob alte Audiodaten erneut abgespielt werden.

```sh
python3 tests/audio/playback.py --card usb --image build/anyos-uefi.img
python3 tests/audio/uac2.py --image build/anyos-uefi.img
rustc --edition 2021 --test tests/audio/usb.rs -o build/audio-usb-test
build/audio-usb-test
rustc --edition 2021 --test tests/audio/mixer.rs -o build/audio-mixer-test
build/audio-mixer-test
```

Der UAC2-Test stellt über einen lokalen Unix-Socket einen synthetischen
High-Speed-Lautsprecher bereit. QEMU benötigt dafür `usb-redir`. Der
Lautsprecher startet mit 44,1 kHz. Der Treiber fragt die unterstützten
Frequenzen ab, stellt über die AudioControl-Schnittstelle 48 kHz ein und
liest Frequenz und Gültigkeit zurück. Der Test schreibt die Nutzdaten
der isochronen Pakete in `uac2-packets.wav` und prüft das Spektrum. Er
verwendet keine USB-Geräte des Hosts.

Der Treiber übernimmt die Ausgabe, wenn noch kein Ausgabegerät aktiv ist.
Er benötigt 48 kHz, Stereo, 16 Bit PCM, einen adaptiven oder synchronen
OUT-Endpunkt und ein Übertragungsintervall von 1 ms. Der Gasttest deckt
UAC1 mit Full Speed und UAC2 mit High Speed am xHCI-Root-Port ab.
UAC2 benötigt eine direkt zugeordnete Taktquelle. Taktumschalter,
asynchrone DACs mit Feedback-Endpunkt und USB-Aufnahme sind noch offen.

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

## Gemeinsamer Wiedergabemixer

```sh
rustc --edition 2021 --test tests/audio/mixer.rs -o build/audio-mixer-test
build/audio-mixer-test
rustc --edition 2021 --test tests/audio/mixer_wake.rs -o build/audio-mixer-wake-test
build/audio-mixer-wake-test
```

Der Test nutzt die Warteschlangen des Kernels direkt. Er prüft Sättigung,
Stereo-Reihenfolge, Verstärkung, Teilannahme, Ringumlauf, getrenntes
Auslaufen und die Zuordnung zu Prozess und Benutzer. Die Einstellungen
zeigen unter **Ton → Anwendungen** die Wiedergabeprozesse des eigenen
Benutzers. Über `Settings --sound` lässt sich diese Seite direkt öffnen.

Für einen Test im Gast zwei Instanzen von `play` mit mindestens zehn
Sekunden langen Sinustönen unterschiedlicher Frequenz starten. Die
Lautstärke eines Prozesses auf die Hälfte stellen und den zweiten separat
stummschalten. Im aufgezeichneten Ausgang muss sich nur die zugehörige
Frequenz ändern. Den längeren Ton weiterlaufen lassen und prüfen, dass
der kürzere Prozess schon vor dem Ende der zweiten Wiedergabe beendet
wird. Nach dem Ende verschwinden die Prozessregler.

Mit zwei getrennten Wiedergabeprozessen im AC’97-Gast ergab die Analyse
von je 200 ms Stereoausgabe folgende Amplituden bei gleichbleibendem
Masterpegel. Die Einstellung 24 % erfolgte per Mausklick in den
Systemeinstellungen.

| Regler 400 Hz | Regler 800 Hz | Amplitude 400 Hz | Amplitude 800 Hz |
|---:|---:|---:|---:|
| 100 | 100 | 3726 | 3726 |
| 50 | 24 | 1863 | 894 |
| 50 | 0 | 1863 | 0 |
| 50 | 100 | 1863 | 3726 |
| 50 | beendet | 1863 | 0 |

## LXE und ALSA

Der Hosttest prüft den realen ALSA-Callback bei teilweise gefülltem Puffer,
Zeitüberschreitung und Fehlern. Er benötigt einen Linux-Host mit
`libasound2-dev`. Das zweite Programm ist ein Linux-x86-64-Gasttest.

```sh
cc -std=c11 -O2 -Wall -Wextra -Werror -DPIC tests/audio/alsa_partial.c -lasound -o build/alsa-partial
build/alsa-partial
cc -O2 -Wall -Wextra -Werror tests/audio/lxe_alsa.c -lasound -lm -o build/tone
```

Für den Gasttest das Programm als `/opt/tone` in das LXE-Dateisystem eines
privaten Overlays kopieren. LXE benötigt `libasound2`, `libasound2-data`,
die mitgelieferte anyOS-ALSA-Konfiguration und das aktuelle PCM-Modul.
Den Gast mit AC97 und privater WAV-Ausgabe wie in `playback.py` starten.
Als Standardnutzer nacheinander ausführen und jeweils auf das Ende warten.

```sh
lxe run --user /opt/tone
lxe run --user /opt/tone mono
```

Nach dem Beenden der VM die Ausgabe auf dem Host prüfen.

```sh
python3 tests/audio/playback.py --lxe-result build/pcm.wav
```

Die erste Spur umfasst 96 000 Stereoframes bei 48 kHz mit 400 Hz links
und 800 Hz rechts. Die zweite umfasst 88 200 Monoframes bei 44,1 kHz.
ALSA wandelt sie auf 48 kHz um und gibt auf beiden Kanälen 600 Hz aus.
Für beide Spuren prüft die Auswertung die Dauer von je zwei Sekunden
mit 20 ms Toleranz, die Kanalbelegung, die Reihenfolge und Aussetzer.

## WXE WinMM (PE32+)

Der Test benötigt einen aktuellen Kernel und den dazugehörigen WXE-Build.
`OUT` bezeichnet den zugehörigen Cargo-Ordner `libwxecore-*/out` mit
`winmm.lib` und `kernel32.lib`.

```sh
clang -target x86_64-windows-msvc -O2 -ffreestanding -c tests/audio/winmm.c -o build/tone.obj
lld-link /entry:start /subsystem:console /nodefaultlib /out:build/tone.exe build/tone.obj "$OUT/winmm.lib" "$OUT/kernel32.lib"
```

`build/tone.exe` als `/System/bin/tone.exe` in ein privates Overlay einspielen.
Mit AC97 und privater WAV-Ausgabe starten. Im Gast als Standardnutzer
`wxe setup` und danach `wxe run /System/bin/tone.exe` aufrufen. Bei Erfolg
endet das Programm mit Code 0, bei einer fehlgeschlagenen Prüfung mit
der Zeilennummer. Nach dem Beenden der VM mit
`python3 tests/audio/playback.py --wxe-result build/pcm.wav` beide
Kanäle auf Frequenz, Dauer, Aussetzer und Übersteuerung prüfen.

WXE mischt bis zu 16 waveOut-Streams pro Prozess. Der Mixer nimmt
16-Bit-PCM mit einem oder zwei Kanälen von 8 bis 48 kHz entgegen und
gibt Stereo mit 48 kHz aus. Eine zweite, stumme Monospur mit 22.050 Hz
prüft die parallele Wiedergabe und die Freigabe des zweiten Handles.
WXE unterstützt Polling, CALLBACK_EVENT und CALLBACK_FUNCTION. Das Programm
prüft die Gerätebeschreibung, die Formatabfrage, Fehlercodes und Freigabe.
Es prüft außerdem die Reihenfolge der Rückrufe beim Öffnen, nach jedem
der beiden Puffer und beim Schließen sowie den Status der Puffer.

## Parallele Wiedergabe mit LXE und WXE

Beide Programme aus den vorigen Abschnitten im selben Overlay bereitstellen.
`tests/audio/cross_runtime.rs` als native anyOS-CLI mit `anyos_std`
bauen und als `/System/bin/mixcheck` hinzufügen. Dazu genügt in einem
temporären Paket direkt unter `build` die CLI-Konfiguration aus `bin/play`
mit eigenem Paketnamen und eigenem `[workspace]`. Im Gast ohne weitere
laufende Audioanwendungen als Standardnutzer `wxe setup` und dann
`mixcheck` ausführen. Die Ausgabe muss zwei unterschiedliche aktive
Mixer-Prozessnummern und anschließend `mixer: exits 0 0` enthalten.

Nach dem Beenden der VM prüft
`python3 tests/audio/cross_runtime.py build/pcm.wav` am AC97-Ausgang
beide Programme unabhängig voneinander. Der LXE-Ton mit 600 Hz muss
gleichzeitig mit dem WXE-Signal von 400 Hz links und 800 Hz rechts
mindestens eine Sekunde lang in derselben Aufnahme zu messen sein.
Die Auswertung erfolgt in 10-ms-Fenstern mit 20 ms Dauertoleranz pro
Quelle. Ein Einzellauf oder zwei nacheinander abgespielte Programme
dürfen den Test nicht bestehen.

## Menüleiste und Eingangsverstärkung

Für diesen Test müssen Kernel und `/System/audiomon` aus demselben Build
stammen. Für den Wiedergabetest oben akzeptiert `--image` auch ein privates
Overlay mit der Endung `.qcow2`. Alle Gäste laufen im Snapshot-Modus.

Starte den Desktop nacheinander mit diesen QEMU-Geräten. Das Backend
`none` greift auf keine Geräte des Hosts zu.

| Zusätzliche Argumente | Erwartetes Menü |
| --- | --- |
| Keine Audiogeräte | Kein Tonsymbol |
| `-audiodev none,id=pcm -device intel-hda -device hda-output,audiodev=pcm,mixer=on` | Nur Lautstärke |
| `-audiodev none,id=pcm -device intel-hda -device hda-micro,audiodev=pcm,mixer=on` | Lautstärke und Mikrofon |
| `-audiodev none,id=pcm -device intel-hda -device hda-duplex,audiodev=pcm,mixer=on` | Lautstärke und Line-In |

Stelle die beiden Regler auf verschiedene Werte, schließe das Menü und
öffne es erneut. Die Eingangsverstärkung folgt den Stufen des Codecs.
Ein Klick auf jedes Symbol soll nur diesen Kanal stummschalten und ein
weiterer Klick den vorherigen Pegel wiederherstellen.

Der HDA-Mikrofonregler setzt eine direkte Verbindung zwischen Eingangspin
und ADC mit regelbarem und stummschaltbarem Verstärker voraus. Er stellt
keine Aufnahmeberechtigung dar und startet keinen Aufnahmestrom.

## Aufnahmefreigabe

Eine App mit Audiorechten kann einen Aufnahmezugriff anfragen. Der
Audiomonitor nennt die Datei, die der Kernel für das Programm geladen hat,
und ihren Ordner, wenn nicht Administratoren das Programm installiert haben.
Ein orangefarbener Punkt markiert die Anfrage, ein roter die Aufnahme.
„Einmal erlauben“ startet die Aufnahme für den anfragenden Thread in
seinem aktuellen Adressraum. Im Tonmenü lässt sich die Freigabe mit
„Aufnahme beenden“ widerrufen. Threadende, Beenden des Audiomonitors
oder Abmeldung verwerfen die Freigabe. Der Kernel verwirft unbeantwortete
Anfragen nach 30 Sekunden und ungenutzte Freigaben nach 5 Sekunden bei
der nächsten Prüfung durch den Audiomonitor oder die App.

Mikrofon, Kamera, Bildschirm und Systemton haben je einen eigenen Platz mit eigener Zustimmung.
Eine App kann also ein Video mit Ton aufnehmen und fragt dafür zweimal. Wird
eine der Freigaben beendet, laufen die anderen weiter.

| SYS_AUDIO_CTL | Argumente | Ergebnis |
| --- | --- | --- |
| 11 | keine, bei den Hosts anderer Systeme das Programm | 0 bei erfolgreicher Anfrage |
| 12 | Ausgabepuffer, Länge | Bis zu 4096 Bytes S16LE, 48 kHz, Stereo. 0 vor Freigabe oder bei leerem Ring |
| 13 | keine | Eigene Anfrage oder Aufnahme beenden |
| 14 | Puffer, 40 bis 43 | Nur Audiomonitor. 40 fragt nach dem Mikrofon, 41 nach der Kamera, 42 nach dem Bildschirm, 43 nach dem Systemton. Mikrofon 1 angefragt, 2 aktiv. Kamera 3 angefragt, 4 aktiv. Bildschirm 5 angefragt, 6 aktiv. Systemton 7 angefragt, 8 aktiv. Puffer (128 Bytes) enthält Anfrage-ID und TID als u32 LE, 32 Byte Programmname und 88 Byte Ort |
| 15 | Anfrage-ID, 1 oder 0 | Nur Audiomonitor. Freigeben oder ablehnen bzw. widerrufen |
| 16 | TID | Nur Compositor. Audiomonitor der angemeldeten Sitzung registrieren |
| 17 | Anfrage-ID | Nur Audiomonitor. Aktive Kameraanzeige bestätigen |

Die Befehle 29 bis 31 gehören zur internen Aufnahmeverwaltung des Kernels.
Die [native Schnittstelle](../../kernel/src/syscall/mod.rs) stellt sie über
`SYS_AUDIO_CTL` nicht bereit. [LXE](../../kernel/src/syscall/linux/mod.rs)
übersetzt die Befehle 6 bis 8 und [WXE](../../kernel/src/syscall/windows/mod.rs)
die Befehle 14 bis 16 in dieser Reihenfolge.

| Kernelintern | Argumente | Ergebnis |
| --- | --- | --- |
| 29 | keine | Systemton anfragen, also was alle Programme zusammen abspielen |
| 30 | Ausgabepuffer, Länge | Wie 12. Liefert nur Ton, den das Gerät schon abgespielt hat, vor der Gesamtlautstärke. 1, wenn nichts spielt. 0 vor der Freigabe oder wenn das Gerät noch Ton schuldet, der dann verspätet kommt |
| 31 | keine | Eigene Anfrage oder Aufnahme des Systemtons beenden |

Fehler liefern `u32::MAX`. Die App erhält weder DMA-Adressen noch Zugriff
auf den Aufnahmering. Der Kernel bevorzugt einen verfügbaren HDA-Eingang.
Andernfalls sucht er ein USB-Mikrofon an einem xHCI-Root-Port. Die
Freigabe bleibt auf diese Geräteverbindung beschränkt. Abziehen, Abmeldung,
Prozessende oder Widerruf beenden die Freigabe. Ein neues Gerät am selben
Port erfordert eine neue Zustimmung.

### Synthetischer VM-Test

Für den Test ausschließlich eine isolierte VM mit synthetischer Tonquelle
verwenden. `tests/audio/capture.rs` als natives Testprogramm mit dem
gleichen Linkerskript wie `bin/play` in ein privates Overlay einfügen.
Kernel, Compositor und Audiomonitor müssen zusammen aktualisiert werden.

```sh
python3 tests/audio/synthetic.py build/audio-synthetic
export ALSA_CONFIG_PATH="$PWD/build/audio-synthetic/alsa.conf"
```

QEMU mit dieser Umgebung und folgenden zusätzlichen Argumenten starten.

```sh
-audiodev alsa,id=pcm,in.dev=synth,out.dev=silent,in.frequency=48000,in.channels=2,in.format=s16 \
-device intel-hda -device hda-micro,audiodev=pcm,mixer=on
```

Als Standardnutzer das Testprogramm starten. Selbstfreigabe und Zugriff
auf die Monitorfunktionen müssen scheitern. Bei Ablehnung bleiben die
Zähler auf null. Bei Freigabe erzeugt der 1-kHz-Ton etwa einen steigenden
Nulldurchgang pro 192 Bytes. Ein Widerruf vor Ablauf von zehn Sekunden
beendet die Übertragung vorzeitig. Nach jedem Lauf muss `after=None`
erscheinen. Die Test-App schreibt keine Audiodateien.


### USB-Mikrofon ohne physische Tonquelle

Der UAC1-Treiber unterstützt synchrone Mono- und Stereo-Mikrofone mit
festen 48 kHz, 16 Bit PCM und einem Paket pro Millisekunde. Er prüft die
Verbindung vom Streaming-Terminal über optionale Feature Units zum
Mikrofon. Mono erscheint in beiden Kanälen der vorhandenen Aufnahme-API.
Der Mikrofonregler steuert den Softwarepegel. Auch ein allein angeschlossenes
Mikrofon erhält ein Symbol ohne zusätzlichen Lautstärkeregler für die Ausgabe.

Der Test benötigt das oben beschriebene private Overlay und QEMU mit
`usb-redir`. Die synthetische Monoquelle sendet einen 1-kHz-Ton. Starte
sie in einem privaten Verzeichnis und verwende den Socket im selben
Terminal für den anschließenden VM-Start.

```sh
micdir=$(mktemp -d)
python3 tests/audio/usb_mic.py "$micdir/mic" &
```

Zusätzliche QEMU-Argumente für diesen Lauf ohne HDA-Gerät

```sh
-device qemu-xhci,id=ux \
-chardev socket,id=fixture,path="$micdir/mic" \
-device usb-redir,id=mic,bus=ux.0,chardev=fixture
```

1. Starte die Test-App als Standardnutzer. Lehne den ersten Antrag ab.
   Bis dahin darf die Quelle keinen Start melden. Die App muss null Bytes melden.
2. Erlaube beim nächsten Start die Aufnahme einmalig. Erst nach Anzeige
   des aktiven Symbols darf die Quelle Daten liefern. Öffne das Mikrofonmenü
   und stoppe die Aufnahme. Die Quelle meldet `stop` und `alternate 0`.
3. Erlaube bei einem neuen Aufruf die Aufnahme und entferne währenddessen
   im QEMU-Monitor das Gerät mit `device_del mic`. Die Aufnahme endet und
   das Symbol verschwindet, sofern kein weiteres Audiogerät vorhanden ist.

In beiden aktiven Läufen entspricht ein steigender Nulldurchgang etwa
192 Bytes. Nach dem Ende muss die App jeweils `after=None` melden.

## Native Gegenprobe zu VLC mit AC97 und NVMe (#2631)

Der Test benötigt FFmpeg und die gemeinsame LXE-Basis. Jeder Aufruf legt
eine eigene Überlagerung an. Der Gast spielt eine 24 Sekunden lange
Stereo-WAV mit 44,1 kHz über `play` ab. QEMU zeichnet mit 48 kHz auf.

```sh
python3 tests/audio/continuous.py --build build/common-base/current --nvme --output build/ac97-tone
python3 tests/audio/continuous.py --build build/common-base/current --nvme --output build/ac97-sweep --sweep
```

Der erste Aufruf verwendet 440 Hz. Beide Varianten zählen innere
Stille ab 30 ms bei −60 dB und erlauben nach Abzug der Randstille
höchstens 30 ms Abweichung von der Solldauer. Die zweite Variante erhöht
die Frequenz linear von 400 auf 1600 Hz. Für jeden steigenden Nulldurchgang
mit Index k ab null muss die Phase `400t + 25t²` um weniger als 0,01 Perioden
von k abweichen. t zählt Sekunden seit dem ersten interpolierten Durchgang.
Der Test erwartet 24 000 Durchgänge und identische Kanäle.

Auf 6fe6ecbe7f40 (0.6.8375, vier vCPUs, 8086:2415) dauerte der
440-Hz-Mitschnitt 25,782 s. Die beiden Frequenzverläufe dauerten 24,003 s
und 33,826 s. Die ersten 471 603 Stereoframes waren bytegleich. Danach
begann der zweite Mitschnitt erneut bei 400 Hz. Die getrennte Auswertung
ergab zunächst 6 344 und anschließend 24 000 steigende Nulldurchgänge.
Die Phasenprüfung des ersten Mitschnitts erfolgte nachträglich.
Keiner der drei Mitschnitte hatte innere Stille ab 30 ms. Alle drei Läufe
scheiterten an der Gastdiagnose mit `SPIN TIMEOUT` (#2563). Der Zusammenhang
mit den Laufzeiten und die Ursache der VLC-Tonlücken bleiben offen.
