# H.264 für Remotedesktop in anyOS

**Stand** — Der portable Encoder liefert dekodierbare H.264-Bilder. Auf dem Linux-Entwicklungsrechner wurde NVENC separat mit der lokalen NVIDIA-API gemessen. In anyOS ist noch kein laufender NVIDIA-Encoder auf echter Hardware nachgewiesen. Die VM ruft den Linux-Adapter nicht auf.

Die [GPU-Startanleitung](gpu-initialisierung.md) beschreibt das separate UEFI-Abbild, die Firmwareprüfung und die derzeit erreichbaren Initialisierungsschritte.

## Was beim Verbindungsaufbau passiert

Der [RDP-Dienst](../system/daemons/rdpd/src/main.rs) prüft den lokalen Encoder. Der Client bietet seine [RDPGFX-Fähigkeiten](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/31c6e2b1-335b-4a75-9454-bb2309958c21) über einen [dynamischen virtuellen Kanal](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/e7f2dee6-be15-4af6-b19a-54b674355047) an. Bei passender Aushandlung erhält er [AVC420 im Annex-B-Format](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/5f12c20e-2ea1-4ad1-a2a0-019ee3893731). Die codierte Größe ist ein Vielfaches von 16. Randpixel füllen den Überstand. Die sichtbaren Rechtecke begrenzen die Anzeige. Microsoft spezifiziert [BT.709 mit vollem Wertebereich](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/954d7546-6873-4466-95c8-20a7569c43e5).

Die Hardwaredekodierung liegt beim Client und hängt auch von [dessen Richtlinien](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-admx-terminalserver#ts_client_disable_hardware_mode) ab. Fehlen die Voraussetzungen für AVC420, bleibt die Bitmap-Übertragung verfügbar. Zum Betrieb siehe [Remotedesktop](rdp.md).

## Encoder und Treiber

- [libvideo_encoder](../libs/libvideo_encoder/src/lib.rs) liefert pro Aufruf ein vollständiges Bild in Darstellungsreihenfolge. Ein Schlüsselbild enthält SPS, PPS und IDR. Der [portable Encoder](../libs/libvideo_encoder/src/baseline.rs) schreibt geänderte 16×16-Blöcke als I_PCM und unveränderte Blöcke als P_Skip. Dieser manuell wählbare Pfad ist bei großflächigen Änderungen datenintensiv.
- Das [lokale Provider-ABI](../libs/libgpu_abi/src/video.rs) erlaubt die einmalige Registrierung fest eingebundener Treiber. [anyos.rs](../libs/libvideo_encoder/src/anyos.rs) verwendet [libsyscall](../libs/libsyscall/src/encoder.rs) und [zeigerfreie Steuerdaten](../libs/libgpu_abi/src/encode.rs). Die [Kernel-Registrierung](../kernel/src/drivers/gpu/video.rs) trennt PCI-Erkennung und Fähigkeiten. Erst nach erfolgreichem Geräteprobeablauf mit Schlüssel- und Folgebild darf `gpuinfo --video` den Beschleuniger melden. Der Probeablauf prüft NAL-Typen. Die unabhängige Dekodierung gehört zum separaten Hardwaretest.
- [nvenc.c](../drivers/gpu/nvidia/nvenc.c) bindet das [NVIDIA Video Codec SDK](https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-video-encoder-api-prog-guide/index.html) lokal für den Linux-Test ein. Der Adapter prüft Format und Encoder, erzeugt einen CUDA-Kontext und codiert H.264 Main mit P2, Ultra Low Latency und konstantem QP 26. Er wird für den anyOS-Kernel und den dortigen Dienst nicht benötigt.
- [AMD VCN](../drivers/gpu/amd/vcn.rs) besitzt ein eigenes Firmwareformat. [Intel-FB](../kernel/src/drivers/gpu/intel_fb.rs) stellt bislang keinen Quick-Sync-Encoder bereit. Die FFmpeg-Auswahl in [libvideo](../libs/libvideo/build-codecs.sh) betrifft die Wiedergabe. Der [LXE-Vulkan-Treiber](../bin/lxe/linux/vulkan/icd.c) bietet bislang keinen [Vulkan-Video-H.264-Encoder](https://docs.vulkan.org/refpages/latest/refpages/source/VK_KHR_video_encode_h264.html). Eine allgemeine Vulkan- oder 3D-Fähigkeit schaltet AVC420 nicht frei.

## NVIDIA unter anyOS

[encode.rs](../drivers/gpu/nvidia/encode.rs) benötigt einen vom PCI-Treiber kontrollierten, exklusiven Kanal. Die Zuordnung in [rm.rs](../drivers/gpu/nvidia/encode/rm.rs) beschränkt sich auf folgende Geräte.

| PCI-Gerät | USERMODE | GPFIFO | NVENC | Umfang |
|---|---|---|---|---|
| [AD102, RTX 4090](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/ad10x.c) `10de:2684` | C561 | C56F | C9B7 | RM-Kanal und H.264-Bildpakete, offline getestet |
| [GB202, RTX 5090](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/subdev/gsp/rm/gb20x.c) `10de:2b85` | C761 | CA6F | CFB7 | RM-Kanalvorbereitung, `Encoder::new` liefert `Unsupported` |

Für [CFB7](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/class/clcfb7.h) enthält die verwendete NVIDIA-Veröffentlichung die Klassenkennung. Das passende Bildlayout, die Falcon-Versionskennung, Abschlussdaten und die Freigabe des FIFO-Eintrags auf CA6F sind noch zu bestimmen. C9B7-Bildpakete gelangen nie an GB202.

### GSP-RM 570.144

1. [gsp.rs](../drivers/gpu/nvidia/gsp.rs) bereitet den Blackwell-Start vor. Vor einer Videositzung muss der native Gerätetreiber die passende Firmware authentifiziert starten, die DMA-Seiten für die beiden Warteschlangen einrichten und den Initialisierungsverkehr verarbeiten. Für AD102 wird ein passender Ada-Startpfad benötigt. Die Funktionen zum Starten und zur Verarbeitung gerätespezifischer Ereignisse sind noch nicht vollständig angebunden.
2. [rpc.rs](../drivers/gpu/nvidia/encode/rpc.rs) implementiert [MSGQ v0](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/shared/msgq/inc/msgq/msgq_priv.h) mit getauschten Lesepositionen für eine physische GPU ohne Confidential Computing. `init_command` initialisiert nur vor dem Start die CPU-Seite. [gsp_queue.rs](../kernel/src/drivers/gpu/video/gsp_queue.rs) serialisiert Zugriffe auf bereits zugeordnete, kohärente DMA-Bereiche. Ein Gerät teilt sich je Richtung einen Nachrichtenzähler einschließlich des Startverkehrs. Der Besitzer muss den GSP benachrichtigen, Ereignisse annehmen und im Fehlerfall den DMA-Speicher bis zur Wiederherstellung sichern.
3. Der [Nachrichtenrahmen](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/inc/kernel/gpu/gsp/message_queue_priv.h) enthält Prüfsumme, Sequenz und Seitenzahl. Pro Nachricht sind bis zu 16 Seiten mit je 4096 Byte möglich. [VRPC v3](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/generated/g_rpc-message-header.h) transportiert die [RM-Parameter](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/nvidia/generated/g_rpc-structures.h) für Steuerung (76), Allokation (103) und Freigabe (10). Die Implementierung verarbeitet flache Parameterblöcke. Sie prüft unter anderem Zähler, Funktionsnummer, Handles, Länge und RM-Status vor dem Kopieren der Antwort. Zwischenzeitliche Ereignisse gehen an den Gerätebesitzer. Bei unklarer Zuordnung oder nach 500 ms ohne Antwort sperrt der Transport die Warteschlange.
4. `Channel::open` prüft die [Klassenliste](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/ctrl/ctrl0080/ctrl0080gpu.h), die [Engine-Instanz](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/ctrl/ctrl2080/ctrl2080gpu.h) und die [MSENC-Abfrage](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/ctrl/ctrl0080/ctrl0080msenc.h). R570 nutzt 100 Klassenplätze, vier Capability-Bytes und ein 368 Byte großes [NV_CHANNEL_ALLOC_PARAMS](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/alloc/alloc_channel.h) auf x86-64. Andere Treiberversionen können davon abweichen. Die Rohwerte sind kein Nachweis eines laufenden H.264-Encoders.

### Anforderungen an die GPU-Warteschlange

Der Gerätebesitzer stellt einen RM-Client mit Device, Subdevice, leerer Kanalgruppe, Context-Share, isoliertem GPU-Adressraum, Fehlernotifier, eigener genullter USERD-Seite und zwei freien Handles bereit. Der Arbeitsbereich muss mindestens `workspace_size(device, width, height)` Byte umfassen, auf 4096 Byte ausgerichtet sein und vollständig in den unteren 40 Bit des GPU-Adressraums liegen. Zulässig sind Vielfache von 16 bis 4096 je Achse und höchstens 4096 × 2160 Pixel insgesamt. Firmwarepakete, GPU-Adressen und Handles entstehen im Kernel.

[ada.rs](../drivers/gpu/nvidia/encode/ada.rs) erzeugt aus XRGB8888 ein gekacheltes NV12-Bild samt [NVENC-8.2-Konfiguration](https://github.com/NVIDIA/open-gpu-doc/blob/9fdf5c4062007929d9f4e6cbad9c9771fe61b880/classes/video/nvenc_drv.h), wechselt zwischen zwei rekonstruierten Referenzen und schreibt die [C9B7-Methoden](https://github.com/NVIDIA/open-gpu-doc/blob/9fdf5c4062007929d9f4e6cbad9c9771fe61b880/classes/video/clc9b7.h). Der Bildauftrag enthält EXECUTE gefolgt von SEMAPHORE_D mit 32-Bit-Release. [nvenc_queue.rs](../kernel/src/drivers/gpu/video/nvenc_queue.rs) veröffentlicht den nächsten der 64 FIFO-Einträge über [C56F USERD](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/570.144/src/common/sdk/nvidia/inc/class/clc56f.h) und das RM-Token. GPGet, Sequenzwort bei Offset `0x2000` und Fehlernotifier müssen übereinstimmen. Bei Timeout nach 100 ms werden die Seiten bis zur Wiederherstellung gesperrt. Vor Ausgabe prüft der Treiber Bildnummer, Firmwarestatus, Bitzahl, Grenzen und NAL-Typ. Der native Pfad für Kachelordnung, Steuerwerte, Firmwareantworten und Abschluss muss noch an einem realen AD102 geprüft werden.

## Reproduzieren

Die ersten beiden Prüfungen brauchen Rust und FFmpeg. Die letzte benötigt zusätzlich Linux, eine NVENC-fähige NVIDIA-GPU, die CUDA-Treiberbibliothek, `libnvidia-encode` und die Header `ffnvcodec` (getestet mit 12.1). `NV_CODEC_INCLUDE` kann auf das Verzeichnis oberhalb von `ffnvcodec` zeigen.

```sh
mkdir -p build/video-encoder
sh libs/libvideo_encoder/check.sh >build/video-encoder/portable.log 2>&1
rustc +stable --edition 2021 --test tests/graphics/nvidia_encode.rs -o build/video-encoder/nvidia_encode
build/video-encoder/nvidia_encode --test-threads=1 >build/video-encoder/native-packets.log 2>&1
NVENC_FULL_HD=1 sh libs/libvideo_encoder/check.sh --nvenc >build/video-encoder/linux-nvenc.log 2>&1
```

Der [Pakettest](../tests/graphics/nvidia_encode.rs) nutzt vorgegebene RM-Antworten und bekannte H.264-Slice-Daten. Er prüft unter anderem Ringumläufe, mehrseitige Nachrichten, Zeitüberschreitungen, Fehler beim Freigeben und die Dekodierbarkeit der vom Treiber gebildeten SPS/PPS. Er greift auf keine GPU zu. Der [portable Rundlauf](../libs/libvideo_encoder/tests/roundtrip.rs) vergleicht 40 dekodierte Bilder mit 92 160 erwarteten YUV-Bytes. Der [Linux-Hardwaretest](../libs/libvideo_encoder/tests/nvenc/main.rs) prüft zwölf Bilder mit 637 × 353 sichtbaren Pixeln sowie optional vier Serien mit je 46 Full-HD-Bildern.

### Linux-Messung am Entwicklungsrechner

RTX 5090 unter Linux, NVIDIA-Treiber 595.99.02. Je Serie liefen fünf Aufwärmbilder und 41 Messbilder nacheinander. Nur der Encoderaufruf wurde gemessen. Bilderzeugung, Desktopaufnahme, Netzwerk, Anzeige und anschließende FFmpeg-Prüfung liegen außerhalb des Zeitfensters. Das Bild hatte 1920 × 1080 sichtbare und 1920 × 1088 codierte Pixel. Ein 16 × 16 Pixel großes Feld wechselte je Bild die Helligkeit. Im zweiten Szenario scrollte zusätzlich ein synthetisches, gut komprimierbares Fenster von 1280 × 720 Pixeln um acht Zeilen.

| Szene | Encoder | Median | p95 | CPU-Zeit Ø | Bytes je Bild Ø |
|---|---|---:|---:|---:|---:|
| Kleinänderung | Portable CPU | 200 µs | 204 µs | 201 µs | 463 |
| Kleinänderung | Linux NVENC | 1528 µs | 1571 µs | 222 µs | 74 |
| Scrollen | Portable CPU | 1400 µs | 1458 µs | 1426 µs | 1 390 108 |
| Scrollen | Linux NVENC | 1510 µs | 1548 µs | 188 µs | 587 |

Beim Scrollen sank die mittlere Prozess-CPU-Zeit um rund 87 %. In beiden Szenarien dauerte der synchrone NVENC-Aufruf länger. Die portable Ausgabe erhält die YUV-Samples exakt, NVENC bei QP 26 arbeitet verlustbehaftet. Die gemessenen Bytezahlen hängen stark vom Inhalt ab. Diese Ergebnisse lassen keine Aussage zur tatsächlichen anyOS-Sitzungslatenz oder zur CPU-Last des Clients zu.

## Nächster Hardwaretest

Auf einem vom anyOS-Treiber exklusiv verwalteten Gerät zuerst den GSP-Start und die Kanalzuordnung protokollieren. Danach mindestens 66 Bilder über einen vollständigen FIFO-Umlauf einschließlich erzwungener IDR-Bilder codieren. Jedes Bild muss in Reihenfolge ohne Decoderfehler erscheinen. Primärfarben, gekachelte Testmuster, Randpixel und wechselnde Helligkeit gegen die Eingabe vergleichen. Nach absichtlich unterbrochener Warteschlange darf kein neuer Auftrag gesperrte Seiten verwenden. Abschließend CPU-Zeit, Übertragungsvolumen und p50/p95 von der Eingabe bis zum sichtbaren Ergebnis mit identischem Client und Bildinhalt für Bitmap und AVC420 vergleichen.
