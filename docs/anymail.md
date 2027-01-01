# anyMail

anyMail zeigt im breiten Layout links die Postfächer, in der Mitte die Nachrichten mit Absender, Datum und Vorschau und rechts die ausgewählte Nachricht. Die Trennlinien lassen sich verschieben. Im Menü **View** stehen weitere Anordnungen zur Verfügung.

## Erste Schritte

Beim ersten Start öffnet sich die Kontowahl. Für Microsoft 365 und Exchange Server gelten die [Hinweise zur Einrichtung](entra.md). Zum Ausprobieren können Administratoren einmalig ein lokales Beispielpostfach auswählen.

In der Symbolleiste kannst du Nachrichten abrufen, eine neue Nachricht verfassen und dem Absender antworten. Im Menü **Nachricht** findest du auch **Allen antworten**, **Weiterleiten**, **Ins Archiv verschieben** und **Löschen**. Beim Verweilen auf einem Symbol erscheint dessen Funktion. Über **…** kannst du Kategorien einblenden, Kontakte öffnen und Konten verwalten. Die Suche bleibt direkt erreichbar.

Im Nachrichtenkopf öffnet **…** die Textansicht, Kopier- und Exportfunktionen. Anhänge haben ein eigenes Menü zum Öffnen und Speichern. Ein Klick auf die Überschrift zeigt alle Anhänge als Liste oder in einer niedrigen Vorschau als Auswahlmenü. Auch **+2** oder eine andere Zahl öffnet das Menü. Ein Häkchen kennzeichnet ausgewählte Dateien. Ein weiterer Klick hebt die Auswahl der jeweiligen Datei auf.

Beim Schreiben kannst du Dateien aus dem Finder oder vom Schreibtisch
ins Nachrichtenfenster ziehen. Die Dateinamen bleiben dabei erhalten.
So kannst du etwa `Brief neu.txt` und `Brief%20neu.txt` als zwei verschiedene
Anhänge hinzufügen. Mit `Strg+S` speicherst du die Nachricht samt Anhängen
als Entwurf.

Der [MCP-Zugang](anymail-mcp.md) ist separat dokumentiert.

## Unterhaltungen

Eine neue Antwort rückt die ganze Unterhaltung nach oben. Zusammengehörige Nachrichten bleiben auch bei geändertem Betreff beieinander, wenn die Antwort auf eine frühere Nachricht verweist. Für die zeitliche Reihenfolge berücksichtigt anyMail die Zeitzonen.

Mit `J` und `K` gehst du in der angezeigten Reihenfolge durch die Liste. Antworten sind unter der zugehörigen Nachricht eingerückt. Findet die Suche nur eine einzelne Antwort, steht diese ohne Einrückung in der Trefferliste.

## Gemeinsamer Posteingang

Wenn du mehrere Konten eingerichtet hast, findest du links den **Gemeinsamen Posteingang**. Er zeigt die lokal gespeicherten Nachrichten aller Posteingänge. Beim Antworten wählt anyMail das Konto aus, das die Nachricht empfangen hat.

Änderungen an Lesestatus und Stern gelten hier nur für die aktuelle Ansicht. Öffne den Posteingang des jeweiligen Kontos, um eine Nachricht dauerhaft zu markieren, zu verschieben oder zu löschen.

## Suche und Filter

Über **… → Kategorien im Posteingang** blendest du die Kategorien über der Nachrichtenliste ein oder aus. Wähle **Primär**, **Transaktionen**, **Updates** oder **Werbung**, um nur diese Nachrichten zu sehen. **Alle** hebt die Kategorieauswahl auf. Bei wenig Platz zeigt anyMail nur die Symbole. Halte den Mauszeiger über ein Symbol, um den Namen zu lesen.

Der Trichter schaltet einen zusätzlichen Filter ein oder aus. Klicke neben dem Trichter auf den aktiven Filter und wähle zum Beispiel **Mit Anhang**. Dieser Filter bleibt auch beim Wechsel zu **Alle** aktiv.

Im Suchfeld kannst du die Vorschläge auf **Dieses Postfach** beschränken oder auf **Alle Postfächer** erweitern. Mit **Betreff** suchst du nur in der Betreffzeile. **Gesamter Text** berücksichtigt zusätzlich Vorschautext, Nachrichtenkennungen im Feld `References` sowie Namen und Adressen von Absendern und Empfängern im Feld **An**. **Cc** und **Bcc** gehören nicht zu dieser Suche. Ab drei Bytes Suchtext durchsucht anyMail auch lokal gespeicherte Nachrichtentexte. Weitere Treffer können deshalb nach und nach in der Liste erscheinen.

## Nachricht exportieren

Mit **Nachricht → Nachricht exportieren …** speicherst du das Original als
`.eml`-Datei mit Kopfzeilen und Anhängen. Im Lesetab exportierst du die dort
geöffnete Nachricht. Wechselst du zurück ins Postfach, gilt die Auswahl in
der Liste.

## Drucken

**Datei → Drucken…** oder **Strg+P** öffnet den Druckdialog für die ausgewählte Nachricht oder den aktiven Tab. In einem eigenen Nachrichtenfenster druckt **Strg+P** dessen Inhalt. Du kannst im Dialog auch eine PDF-Datei speichern.

Die Ausgabe enthält die Kopfzeilen und den Nachrichtentext. Bei reinen HTML-Nachrichten wird der Text aus dem HTML übernommen. Anhänge werden gezählt und bleiben separate Dateien.

## Tastaturkürzel

Die Kürzel sind in [events.rs](../apps/anymail/src/ui/events.rs) (Hauptfenster),
[msgview.rs](../apps/anymail/src/msgview.rs) (Nachrichten-Tabs und -Fenster),
[compose_win.rs](../apps/anymail/src/compose_win.rs) (Verfassen) und
[format_bar.rs](../apps/anymail/src/ui/format_bar.rs) (Formatierung) umgesetzt.
Buchstaben wirken unabhängig von Groß- und Kleinschreibung.

### Hauptfenster

| Kürzel | Aktion |
|---|---|
| `Strg+N` | Neue Nachricht |
| `Strg+R` | Antworten |
| `Strg+Umschalt+R` | Allen antworten |
| `Strg+F` | Suchfeld fokussieren |
| `Strg+M` | Neue Mails abrufen |
| `Strg+U` | Quelltext der gewählten Nachricht öffnen |
| `Strg+W` | Aktiven Nachrichten-Tab schließen |
| `Strg+Tab` / `Strg+Umschalt+Tab` | Nächster / vorheriger Tab |
| `Strg++` / `Strg+=` | Schrift in der Vorschau oder im aktiven Tab vergrößern |
| `Strg+-` | Schrift in der Vorschau oder im aktiven Tab verkleinern |
| `Strg+0` | Zoom der Vorschau oder des aktiven Tabs zurücksetzen |
| `J` / `↓` | Nächste Nachricht wählen |
| `K` / `↑` | Vorherige Nachricht wählen |
| `Enter` | Gewählte Nachricht in einem Tab öffnen |
| `R` | Antworten |
| `A` | Archivieren |
| `S` | Stern setzen oder entfernen |
| `U` | Als ungelesen markieren |
| `Entf` | Löschen |
| `F5` | Neue Mails abrufen |
| `F2` | Kontoeinstellungen öffnen |

Die Listenkürzel `J`, `K`, `↑`, `↓`, `Enter`, `S`, `U`, `A` und `Entf` gelten im
Postfach. Wenn du eine Nachricht in einem eigenen Tab liest, bleibt die
Auswahl im Postfach unverändert. Über den Postfach-Tab kommst du zurück zur
Liste. Mit `R` antwortest du direkt auf die Nachricht im aktiven Tab.

### Nachrichtenfenster

| Kürzel | Aktion |
|---|---|
| `Strg+W` | Fenster schließen |
| `Strg++` / `Strg+=` | Schrift vergrößern |
| `Strg+-` | Schrift verkleinern |
| `Strg+0` | Zoom zurücksetzen |

Die Vorschau, jeder Tab und jedes Nachrichtenfenster haben einen eigenen
Zoomwert. Jeder Schritt ändert ihn um zehn Prozentpunkte zwischen 50 und
200 Prozent. `Strg+0` stellt 100 Prozent ein.

### Verfassen

| Kürzel | Aktion |
|---|---|
| `Strg+S` | Entwurf speichern |
| `Strg+Enter` | Senden |
| `Strg+K` | Link einfügen |
| `Strg+F` / `Strg+H` | Suchen und Ersetzen |
| `Strg+B` | Fett |
| `Strg+I` | Kursiv |
| `Strg+U` | Unterstrichen |
| `Strg+Z` | Rückgängig |
| `Strg+Y` | Wiederholen |

Die Kürzel `Strg+B`, `Strg+I`, `Strg+U`, `Strg+Z` und `Strg+Y` stehen als
Tooltips an den Schaltflächen der Formatierungsleiste. Sie werden vom
Rich-Text-Editor behandelt, nicht vom Fenster.

## Funktionen für Mail-Profis

| Funktion | Bedienung | Code |
|---|---|---|
| Kalendereinladung (.ics) | Banner im Kopf der Nachricht mit Annehmen / Vorläufig / Ablehnen; die Antwort geht als iTIP-`REPLY` an den Organisator | `mail/ical.rs`, `invite.rs` |
| Abmelden bei Newslettern | Schaltfläche „Unsubscribe“ bei Mails mit `List-Unsubscribe`; bevorzugt One-Click-POST (RFC 8058), sonst `mailto:`, sonst Webseite im Browser. Vorher Rückfrage | `unsub.rs` |
| Senden rückgängig | Einstellungen > Sending: Haltezeit 0–30 s. Nach dem Senden erscheint ein Fenster mit Countdown und „Undo“, das die Mail wieder im Editor öffnet | `outbox.rs` |
| Später senden | Uhr-Symbol im Verfassen-Fenster: Vorgaben oder freie Uhrzeit. Die Mail liegt bis dahin im Postausgang (`extras.json`, `outbox/`) | `outbox.rs`, `dialogs.rs` |
| Snooze | Rechtsklick auf eine Nachricht > „Snooze...“. Die Mail wird in der Liste ausgeblendet und kommt zur gewählten Zeit als ungelesen zurück | `snooze.rs` |
| Abwesenheitsnotiz | Einstellungen > Sending > „Out of office...“: Zeitraum, Betreff, Text je Konto | `vacation.rs`, `delivery.rs` |
| Postausgang / Snooze-Liste | Einstellungen > Sending > „Outbox and snoozed messages...“ | `delivery.rs` |

Grenzen:

- Abwesenheitsnotiz, Später senden und Snooze laufen **im Client**: anyMail muss
  zum gewählten Zeitpunkt laufen. Ein serverseitiger Responder (Sieve /
  Exchange-Regel) ist nicht umgesetzt.
- Die Abwesenheitsnotiz antwortet pro Absender höchstens einmal pro Woche und
  nie auf Listen-, Bulk- oder Robot-Mails (`List-Id`, `Precedence`,
  `Auto-Submitted`, `noreply`) und nur auf Mails, die an das Konto adressiert sind.
- Einladungen werden beantwortet, aber nicht in die Kalender-App übernommen.
- PGP und S/MIME sind nicht umgesetzt (kein OpenPGP-/CMS-Stack im System).

## Signierte und verschlüsselte Mails (S/MIME und OpenPGP)

Die Kryptografie liegt in `libs/libmailcrypt` (no_std, nutzt die Primitive aus `libtls`); `apps/anymail/src/secure.rs` verwaltet Schlüssel und verbindet sie mit Anzeige und Verfassen-Fenster, `keys_win.rs` ist die Verwaltung („Einstellungen → Senden → Schlüssel und Zertifikate...“).

| Funktion | Verhalten |
|---|---|
| Anzeige | Signaturen werden geprüft, verschlüsselte Mails entschlüsselt (S/MIME `pkcs7-mime`, PGP/MIME, Inline-PGP, auch signiert+verschlüsselt, bis 3 Ebenen). Ergebnis als Zeilen im Kopf der Nachricht (grün / orange / rot). `smime.p7s` und `signature.asc` werden ausgeblendet. Ergebnisse werden pro Sitzung zwischengespeichert |
| Vertrauen (S/MIME) | Kette muss zu einer importierten, vertrauenswürdigen CA oder einem eigenen Zertifikat führen; sonst Hinweis „nicht vertrauenswürdig“. Zertifikate gültig signierender Absender werden automatisch als Kontakt gemerkt. Absenderadresse muss im Zertifikat stehen |
| Verfassen | Auswahl „Sicherheit“: S/MIME oder OpenPGP, signieren / verschlüsseln / beides. Empfänger = To + Cc + Bcc + man selbst; fehlt ein Zertifikat/Schlüssel, wird der Versand mit Liste der Adressen abgebrochen. Entwürfe werden nie verschlüsselt |
| Schlüsselablage | Öffentliches (Kontakt-Zertifikate, PGP-Public-Keys, CAs) in `<Mail-Ordner>/keys/` mit `index.json`. **Private** Schlüssel nur im keyringd unter `mail/<id>`: S/MIME als PEM (Zertifikat, Kette, Schlüssel), PGP als Secret-Key-Blob samt Passphrase (max. 16 KiB) |

Unterstützt: RSA (PKCS#1 v1.5), SHA-1/256/384/512, AES-CBC (CMS), PKCS#12 mit PBES2/AES, OpenPGP-Schlüssel RSA, Ed25519, Curve25519 (Verschlüsselung), ECDSA P-256 (Prüfung), SEIPD v1 mit MDC, AEAD/OCB (GnuPG 2.4), Kompression ZIP/ZLIB (kein BZip2), S2K iterated+salted.

Grenzen: kein 3DES/RC2 und kein altes PKCS#12 (RC2/3DES; mit `openssl pkcs12 -export -keypbe AES-256-CBC -certpbe AES-256-CBC` neu erzeugen), kein OAEP/ECDH in CMS, kein EAX / SEIPD v2, keine Schlüsselerzeugung, keine Clearsign-Signaturen, Bindungssignaturen und Widerrufe von PGP-Schlüsseln werden nicht kryptografisch geprüft, kein Argon2-S2K. Getestet gegen OpenSSL 3.0 und GnuPG 2.4 (Verifizieren, Entschlüsseln und Gegenprobe der eigenen Ausgabe).
