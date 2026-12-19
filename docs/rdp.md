# Remotedesktop in anyOS

## Verbindung herstellen

1. Lokal als Administrator die **Einstellungen** öffnen und **Remotedesktop (RDP)** wählen. Die Seite ist auch über `Settings --rdp` erreichbar.
2. Den TCP-Port auswählen, die gewünschten lokalen Konten ankreuzen, den Fernzugriff einschalten und **Übernehmen** wählen. Voreingestellt sind Port 3389 und ausgeschalteter Zugriff. Nur UID 0 kann die Freigabe ändern.
3. Am Rechner muss bereits das freigegebene Konto angemeldet sein. Für den Fernzugriff ist ein nicht leeres lokales Kennwort erforderlich. Der entfernte Benutzer sieht denselben Hauptbildschirm wie die Person am Rechner.
4. Den SHA-256-Fingerabdruck aus den Einstellungen am Client vergleichen. Der Dienst erzeugt einen neuen Schlüssel im Arbeitsspeicher, wenn er den Listener öffnet. Nach Neustart oder einer Änderung der Freigabe den neuen Wert vor der Anmeldung prüfen.

Mit `svc status rdpd` lässt sich der Zustand prüfen. `ready` bedeutet, dass der Dienst die Einstellungen überwacht. Erst `listening` signalisiert einen offenen Port. Bei `disabled` bleibt der Zugang geschlossen.

## Mit der anyOS-App verbinden

Im Programme-Ordner **Remote Desktop** öffnen. Den Namen oder die IPv4-Adresse des Zielgeräts eintragen. Bei einem abweichenden Port **Port ändern** wählen. Über **Weiter** zur Anmeldung wechseln.

Konto und Passwort des Zielgeräts eingeben und **Verbinden** wählen. Beim ersten Kontakt zeigt die App den Rechnernamen, den Port und den SHA-256-Fingerabdruck des Serverzertifikats an. Den Wert mit den Einstellungen des Zielgeräts vergleichen. Bei Übereinstimmung **Vertrauen** wählen. Eine Eingabe des Fingerabdrucks entfällt.

Die App speichert den bestätigten SHA-256-Wert im anyOS-Schlüsselbund. Jeder Benutzer hat eigene Einträge pro Rechnername oder IPv4-Adresse und Port. Sie bleiben nach dem Neustart erhalten. Ein anderer Name für denselben Rechner erfordert eine eigene Bestätigung. Bei einem Zertifikatswechsel erscheint eine Warnung. Vor der Bestätigung überträgt die App keine Anmeldedaten. Bei unerwarteten Änderungen abbrechen und die Identität des Zielgeräts prüfen. Der Client verwendet einen direkten Zertifikatsvergleich ohne Prüfung durch eine Zertifizierungsstelle. Ist der Schlüsselbund nicht verfügbar, bricht die App die Verbindung ab.

### Windows Server

Auf dem Server muss Remotedesktop für das gewünschte Konto freigegeben sein. Die Authentifizierung auf Netzwerkebene (NLA) kann aktiviert bleiben. Das Konto bestimmt das Anmeldeverfahren.

| Eingabe | Verfahren |
| --- | --- |
| `anna@firma.example` | Kerberos über NLA. Als Rechner den vollständigen DNS-Namen wie `desktop.firma.example` eingeben. |
| `anna` oder `FIRMA\anna` | NTLMv2 bei NLA. Bei einem Server ohne NLA wird die klassische RDP-Anmeldung innerhalb von TLS verwendet. |

Für Kerberos sucht die App im internen DNS nach `_kerberos._tcp.<Domäne>`. Sie berücksichtigt Priorität, Gewicht und Port der SRV-Einträge und versucht bei einem Verbindungsfehler weitere Controller. Fehlen die Einträge, verwendet sie die IPv4-Adresse der Domäne und TCP-Port 88. Ein explizit deaktivierter Dienst beendet die Anmeldung. Der Server benötigt den Dienstnamen `TERMSRV/desktop.firma.example`. Die Systemuhr muss mit der Domäne synchronisiert sein. Der Client verwendet AES256-CTS-HMAC-SHA1-96 und Passwort-Vorauthentifizierung. Bei einer Vertrauensstellung kann der Kerberos-Server auf eine andere Domäne verweisen. Die App akzeptiert bis zu acht verschiedene Domänen in einer Kette und prüft bei jedem Schritt den ausgestellten Dienstnamen. Die Passwort-Vorauthentifizierung erfolgt nur in der Heimatdomäne. Er holt die Tickets für jede Verbindung neu. Bei einem Fehler bricht die Anmeldung ab. Der Client wechselt bei dieser Kontoform weder auf NTLM noch auf eine Anmeldung ohne NLA.

Die App speichert kein Passwort. Zum Beenden das Sitzungsfenster schließen oder **Trennen** wählen. Das trennt die Verbindung, während die Sitzung auf dem Server weiterlaufen kann.

Der Client unterstützt TLS 1.2 sowie [CredSSP](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-cssp/385a7489-d46b-464c-b224-f7340e308a5c) ab Version 5 über Kerberos oder NTLMv2. Er prüft die Bindung an den öffentlichen Schlüssel des TLS-Servers vor der geschützten Übergabe der Anmeldedaten. Bei HYBRID_EX prüft er zusätzlich das [Ergebnis der Zugriffsprüfung](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/d0e560a3-25cb-4563-8bdc-6c4cc625bbfc). Der anyOS-Dienst verwendet weiterhin den TLS-Modus ohne NLA. Ein fehlgeschlagener NLA-Versuch führt zu keinem zweiten Anmeldeversuch mit schwächerem Verfahren.

Geprüft mit Windows Server 2022 Standard Evaluation (Server Core mit lokalem Konto sowie als Active-Directory-Domänencontroller mit Kerberos) und dem anyOS-Testserver. Der Client unterstützt komprimierte 16- und 24-Bit-Bitmaps, unkomprimierte 32-Bit-Bilder, Tastatur und Maus. Die angeforderte Auflösung richtet sich nach dem lokalen Bildschirm. Smartcards, RD Gateway, mehrere Monitore und die Umleitung von Audio, Zwischenablage oder Laufwerken sind nicht implementiert.

### Client prüfen

Nach dem Bau der x64-BearSSL-Bibliothek und des Clients führt `tests/rdp_pair.sh` unter Linux mit Rust stable die lokalen Protokolltests aus. Der Test verwendet die bereits heruntergeladenen Cargo-Abhängigkeiten. Für den Integrationstest mit Windows Server die Zertifikatsentscheidung einmal bestätigen, eine Sitzung öffnen, die Eingabe in PowerShell prüfen, trennen und anyOS neu starten. Mit identischem Ziel und Zertifikat muss der zweite Verbindungsaufbau ohne erneute Bestätigung gelingen. Einen unerwarteten Zertifikatswechsel ablehnen.

## Mit FreeRDP verbinden

Ein FreeRDP-3-Aufruf für ein Testnetz kann so aussehen. Die Werte in spitzen Klammern ersetzen. Den Fingerabdruck ohne Trennzeichen angeben. Der Client fragt das Kennwort ab.

```sh
xfreerdp /v:<Rechner>:3389 /u:<Konto> /sec:tls /cert:fingerprint:sha256:<64-Hexzeichen> -clipboard
```

Der Dienst verlangt TLS 1.2 und lässt immer nur eine Verbindung zu. Er verwendet [BearSSL](https://bearssl.org/api1.html), den anyOS-Netzwerkstack und die lokale Kontoverwaltung. Die Freigabe ist an UID, Kontonamen und die Generation der lokalen Sitzung gebunden. Nach Abmeldung, einem Wechsel der Freigabe oder einer Änderung der Bildschirmgröße ist eine neue Verbindung erforderlich. Leere Listen, unvollständige Einträge und fehlende Hardware- oder VirtIO-Zufallsquellen lassen keine Verbindung zu.

**Einsatzgrenze**  Für ein isoliertes Testnetz vorgesehen. Es fehlen insbesondere NLA/CredSSP, dauerhaft verwaltete Zertifikate, eine vollständige Absenderbindung der lokalen Verwaltungs-IPC und ein Test mit dem originalen Windows-Client. Die Anmeldung erfolgt über den verschlüsselten RDP-Client-Info-Austausch. Keine unabhängigen Benutzersitzungen, keine Laufwerks-, Zwischenablage- oder Audio-Umleitung. Eine öffentliche Freigabe ins Internet ist damit nicht erprobt.

## Bild und Eingabe

Der [Server](../system/daemons/rdpd/src/main.rs) implementiert den [RDP-Verbindungsablauf](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/023f1e69-cfe8-4ee6-9ee0-7e759fb4e4ee). Der Compositor meldet neue Frames nach der Ausgabe. Bei unverändertem Bild entfällt die laufende Vollbildkopie. Alle 500 ms gibt es eine Kontrollaufnahme für direkte Ausgaben und Modusänderungen. Die Maus- und Tastaturereignisse erreichen den nativen Compositor.

- **Bitmap** überträgt Änderungen verlustfrei. Der Server vergleicht 32 × 32 Pixel große Kacheln, vereinigt benachbarte Änderungen und komprimiert 24 oder 32 Bit pro Pixel. Das ist der Standard ohne verfügbaren Hardware-Encoder.
- **AVC420** benötigt einen lokalen Encoder und die [Grafikfunktionen des Clients](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/9cc3cf56-148d-44bf-9dea-5f5e6970c00f). Der Server verwendet DRDYNVC und [RDPGFX mit H.264](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/fb919fce-cc97-4d2b-8cf5-a737a00ef1a6). Die Farbumwandlung folgt [BT.709 mit vollem Wertebereich](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/954d7546-6873-4466-95c8-20a7569c43e5). Hat der Client keinen passenden Decoder, bleibt Bitmap aktiv. Ob der Client Hardware zum Dekodieren einsetzt, entscheidet der Client.
- **Software-H.264** ist ein separat zuschaltbarer Versuchsmodus. Für FreeRDP ist dafür `/gfx:AVC420` erforderlich. Der portable Encoder verwendet unkomprimierte Makroblöcke für geänderte Bildbereiche und überspringt unveränderte Blöcke in Folgebildern. Bewegung kann die Datenrate stark erhöhen. Für Text und Bedienung empfiehlt sich zunächst der Bitmap-Modus.

## Native Treiber

[Die Encoder-Dokumentation](rdp-hardware.md) beschreibt den GSP-RM-Transport, die Pakettests und die Messwerte für NVENC.

`gpuinfo --video` listet PCI-Grafikgeräte und die gemeldeten H.264-Fähigkeiten auf. Ein bekanntes Paketformat alleine setzt das Feld `hardware-avc420` nicht. [Der Videodienst im Kernel](../kernel/src/drivers/gpu/video.rs) verlangt eine eigene Gerätewarteschlange und prüft zunächst den Rückgabestrom eines Startbildes und eines Folgeframes. Diese Prüfung erkennt die notwendigen NAL-Typen. Eine unabhängige Dekodierung und ein Vergleich der Pixel bleiben Teil des Hardwaretests.

Der [native Bootpfad](gpu-initialisierung.md) prüft den Gerätebesitzer und die Firmware. `chip-verified` bestätigt Chip oder VCN-Instanz. `firmware-checked` meldet die Dateiprüfung, `staged` die vorbereiteten Speicherbereiche. Für eine Sitzung müssen anschließend noch die Videoprozessoren starten und die isolierten Warteschlangen laufen.

- [AMD VCN 3.1.2](../tests/graphics/amd_vcn.md) liest die IP-Tabelle, wertet ATOM und ACPI VFCT aus und prüft das SMU-Protokoll. Erst nach den Speicher- und Besitzprüfungen kommt der PSP-Ring für die Authentifizierung infrage.
- Bei NVIDIA vergleicht der Kernel die [Chipkennung aus PMC_BOOT_0](https://github.com/torvalds/linux/blob/master/drivers/gpu/drm/nouveau/nvkm/engine/device/base.c) mit der PCI-ID. Der Kernel prüft die [GB202-Dateien für GSP-RM 570.144](../tests/graphics/nvidia.md). Der [native Encoder](../drivers/gpu/nvidia/encode.rs) erzeugt Bildbefehle für AD102. Für GB202 ist die Kanalauswahl implementiert, der Bildauftrag bleibt gesperrt. [C56F](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/main/src/common/sdk/nvidia/inc/class/clc56f.h) und [CA6F](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/main/src/common/sdk/nvidia/inc/class/clca6f.h) unterscheiden sich auch beim Auslesen des Warteschlangenstands.
- Die [Tests der Kernel-Warteschlangen](../tests/graphics/video_queues.rs) verwenden lokalen Arbeitsspeicher. Sie prüfen unter anderem die Reihenfolge der Schreibvorgänge, den gemeinsamen GSP-Zugriff, abgelaufene Wartezeiten und das Sperren defekter Warteschlangen.

## Reproduzieren

Der Integrationstest verlangt eine vorbereitete anyOS-Testplatte mit 4096 MiB, root-Testanmeldung, Xvfb, Pillow, libXtst und FreeRDP 3. Er kopiert die Platte in ein privates Verzeichnis, richtet in einem flüchtigen Snapshot ein zufälliges Testkennwort ein und öffnet die Portweiterleitung nur auf dem lokalen Loopback-Interface. Das Ausgangsimage bleibt unverändert. Die Anmeldedaten gehen über stdin an den Client. Der Test vergleicht den Zertifikatsfingerabdruck, misst 40 Tastendrücke mit wechselnden Abständen und beendet die Freigabe mit der Maus in den Einstellungen.

```sh
xvfb-run -a -s '-screen 0 1024x768x24' python3 tests/compat/rdp_desktop.py \
    --image build/anyos.img --output build/rdp-check
xvfb-run -a -s '-screen 0 1024x768x24' python3 tests/compat/rdp_desktop.py \
    --image build/anyos.img --output build/rdp-avc --avc
sh libs/libvideo_encoder/check.sh
rustc --edition 2021 --test tests/graphics/video_queues.rs -o build/video-queues
build/video-queues
rustc --edition 2021 --test system/daemons/rdpd/src/desktop/tests.rs -o build/desktop-tests
build/desktop-tests
```

Die Messung beginnt am Eingabeereignis des X11-Testclients und endet beim ersten erkannten Zeichen im Client-Fenster. Sie umfasst den lokalen Transport und den Gast, aber keinen physischen Monitor. Eine andere Netzwerkstrecke, höhere Auflösungen und ein anderer Decoder können die Zahlen verändern.

## Kerberos lokal testen

`bash tests/rdp_kerberos_lab.sh` startet zwei temporäre MIT-KDCs auf den lokalen Loopback-Ports 19888 und 19889. Der Test benötigt die MIT-Werkzeuge `krb5kdc`, `kdb5_util`, `kadmin.local` im Suchpfad sowie Python mit `gssapi`. Das Skript erzeugt eine Vertrauensstellung zwischen zwei Testdomänen, prüft die gegenseitige Anmeldung über SPNEGO und den verschlüsselten Nachrichtenaustausch mit einer unabhängigen GSSAPI-Implementierung. Beim Beenden entfernt es die Testdaten. Die normale Suite `bash tests/rdp_pair.sh` läuft ohne KDC.
