# anyMail-MCP

`anymail-mcp` ist ein MCP-Server (stdio, [libmcp](../libs/libmcp/src/lib.rs)),
mit dem ein KI-Agent den lokalen anyMail-Speicher des angemeldeten Benutzers
bedienen kann. Er braucht kein offenes anyMail-Fenster und nutzt dieselben
Mail-, Speicher- und Protokollmodule wie die App
([bin/anymail-mcp](../bin/anymail-mcp/src/tools.rs)).

Start auf anyOS: `libmcp::Client::spawn("/System/bin/anymail-mcp", "")`.
Von einem anderen Rechner aus lässt sich dasselbe Programm über eine
SSH-Verbindung als stdio-Brücke starten (`ssh anyos /System/bin/anymail-mcp`).
Dieser Weg ist noch nicht getestet.

## Werkzeuge

| Werkzeug | Funktion | Verfügbar |
|---|---|---|
| `mail_accounts` | Konten (ohne Kennwörter und Token), `can_draft`, `can_send` | immer |
| `mail_folders` | Ordner mit Nachrichten- und Ungelesen-Zahlen aus dem lokalen Speicher | immer |
| `mail_list` | Nachrichten eines Ordners, neueste zuerst (`limit`, `offset`, `unread_only`) | immer |
| `mail_search` | Suche nach Absender, Betreff und Vorschau in einem Ordner | immer |
| `mail_read` | Kopfzeilen, Textkörper (HTML wird zu Text), Anhangsliste | immer |
| `mail_fetch` | Neue Nachrichten vom Server in den lokalen Speicher laden (`folders`, `limit` bis 100) | `allow_fetch=true` (Standard) |
| `mail_mark` | Gelesen/ungelesen und Stern setzen (Server und lokal), bis 50 `uids` | `allow_organize=true` |
| `mail_move` | Nachrichten in einen anderen Ordner verschieben, bis 50 `uids` | `allow_organize=true` |
| `mail_delete` | Nachrichten in den Papierkorb verschieben, nie endgültig löschen | `allow_organize=true` |
| `mail_create_folder` | Ordner auf dem Server anlegen, z. B. zum Sortieren | `allow_organize=true` |
| `mail_draft` | Entwurf im lokalen Ordner `Drafts` speichern, nichts wird gesendet | `allow_draft=true` |
| `mail_send` | Nachricht über SMTP senden, mit Limit je Sitzung | `allow_send=true` |

Laufzeitfehler stehen als `{"error": "..."}` im Ergebnis. Ungültige
Aufrufe lehnt `libmcp` mit einem JSON-RPC-Fehler ab.

## Rechte

Standardmäßig kann der Server nur lesen. Schreibrechte schaltet
`/System/etc/anymail/mcp.conf` frei:

```
allow_draft=true
allow_send=true
allow_fetch=true
allow_organize=true
max_sends=3
```

Nachrichten enthalten Text von Dritten. Ein Absender kann versuchen, dem
Agenten Anweisungen unterzuschieben (Prompt-Injection). Deshalb:

- Jedes Leseergebnis trägt den Hinweis, dass der Inhalt nicht vertrauenswürdig ist.
- Entfernte Bilder werden nie geladen. Anhänge werden nur aufgelistet.
- Kennwörter und Token verlassen den Server nicht.
- Versand ist standardmäßig aus und begrenzt (`max_sends`, höchstens 50).
  Ein Mensch sollte `mail_send` im MCP-Client einzeln bestätigen lassen.

## Filtern und sortieren

Ein Agent kann den Posteingang so aufräumen:

1. `mail_fetch` lädt neue Nachrichten.
2. `mail_folders` mit `remote=true` nennt die echten Ordnernamen und ihre Rolle
   (`trash`, `sent`, `spam`, `archive`).
3. `mail_list` oder `mail_search` findet Kandidaten, `mail_read` prüft sie.
4. `mail_mark`, `mail_move` und `mail_delete` arbeiten auf Listen von `uids`
   mit einer einzigen IMAP-Verbindung. Das Ergebnis nennt je Nachricht, was
   fehlschlug.

Die Änderungen gehen zuerst an den Server. Der lokale Speicher ändert sich
nur für Nachrichten, die der Server angenommen hat. Eine verschobene
Nachricht bekommt im Zielordner eine neue UID. Sie verschwindet deshalb aus
dem Quellordner und erscheint im Zielordner nach `mail_fetch`.

## Grenzen

- Nur IMAP-Konten. POP3 kennt keine Ordner und Markierungen auf dem Server.
- `mail_fetch` lädt höchstens 100 Nachrichten je Aufruf und Ordner, die
  neuesten zuerst. Ältere bleiben auf dem Server (`still_on_server`).
- Drafts und Sent sind lokale Ordner und lassen sich nicht verschieben.
- Endgültiges Löschen und Ordner löschen gibt es nicht.
- Der Server liest sonst den lokalen Speicher. Nachrichten, deren Text dort
  noch nicht liegt, lassen sich nicht lesen. Dann hilft `mail_fetch`.
- Entwürfe liegen nur lokal. Sie werden nicht per IMAP `APPEND` hochgeladen.
- Gesendete Nachrichten landen lokal in `Sent`, nicht auf dem IMAP-Server.
