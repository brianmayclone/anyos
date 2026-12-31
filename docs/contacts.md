# Zentrales Adressbuch (`contactsd`) — Entwurf

Status: **Phasen 1–3 implementiert** (Daemon, Client-Lib, GUI, Import/Export, CardDAV-Abgleich).
Phase 4 (Google/Microsoft) und 5 (LDAP, Thunderbird, searchd) sind offen. Siehe
[Implementierungsstand](#implementierungsstand) für alles, was vom ursprünglichen Entwurf abweicht.

## Ausgangslage

- Das einzige Adressbuch liegt heute in anyMail (`apps/anymail/src/storage/contacts.rs`).
  Es hat die Felder name / email / notes / group, liegt als JSON in confd
  (`config/contacts_json`) und dient der Autovervollständigung.
- Andere Apps können es nicht nutzen. Es gibt weder Telefonnummern und Adressen
  noch mehrere Mail-Adressen, Fotos, Geburtstage oder einen Abgleich mit externen Diensten.
- Bausteine, die wir wiederverwenden können:
  - `keyringd` / `libkeyring`: Muster für Daemon + Pipe-IPC + Identität über Kernel-UID/App-ID
    ([keyring.md](keyring.md)) und für Zugangsdaten.
  - anyMail `oauth.rs`: OAuth2 + PKCE + Loopback für Google und Microsoft.
    Das muss in eine gemeinsame Lib wandern (`libauth`).
  - `libhttp`, `libtls` (Shared TLS): Transport für CardDAV und REST.
  - `searchd`: kann Kontakte indexieren (systemweite Suche).
  - `libanyui` `AutoCompleteTextField`: existiert schon.

## Ziele

1. **Ein** Adressbuch pro User, das alle Apps nutzen (Mail, Chat, Telefonie/VoIP, Kalender, Spotlight/searchd).
2. Reichhaltiges Datenmodell, das verlustfrei auf vCard abbildbar ist.
3. **Import/Export** (vCard, CSV) von Anfang an.
4. **Abgleich** mit externen Diensten (CardDAV, Google, Microsoft 365), zuerst einseitig, dann bidirektional.
5. Zugriffskontrolle pro App. Zugangsdaten gehören ins Keyring, nie in die Kontaktdaten.

Nicht-Ziele (v1): Gruppen-Chat-Verzeichnisse, gemeinsame Adressbücher für mehrere
anyOS-User, Telefonbuch-Lookup im Internet.

## Architektur

```
 anymail  anychat  calendar  searchd  contacts-app (GUI)
    \        |        |        |        /
     +-------+--- libcontacts (Client, Pipe-IPC) ---+
                          |
                     contactsd  (Daemon, ein Prozess für alle User)
          +---------------+-----------------+
          | Store         | Change-Log      | Sync-Engine
          | (pro User)    | (Events)        | (Provider-Plugins)
          +---------------+-----------------+
                          |                      |
                 Home/.contacts/*           keyringd (Tokens/Passwörter)
                                                 |
                              CardDAV · Google People · MS Graph
```

- **`system/daemons/contactsd`**: besitzt Store, Rechteprüfung, Suche und Sync.
  Start über `/System/etc/svc/contactsd` wie `keyringd`.
- **`libs/libcontacts`**: Client-Crate analog zu `libkeyring`. Pipe `contactsd`,
  Antwortpipe pro Client, 5-s-Timeout, `Error::{Unavailable, Denied, NotFound, Invalid, Conflict}`.
  Mit `host`-Feature, damit `tools/anymail-host` und Tests es nutzen können.
- **`apps/contacts`**: GUI-App (Liste, Detailansicht, Gruppen, Dubletten, Import/Export, Sync-Konten).
- **Bibliothek `libvcard`** (no_std): Parser/Writer für vCard 3.0 und 4.0. Wird
  von contactsd und libcontacts gemeinsam genutzt. CSV bleibt in contactsd.

## Datenmodell

Orientiert an vCard 4.0 (RFC 6350), damit Import/Export verlustfrei bleibt.

```rust
struct Contact {
    id: Uuid,                 // lokal stabil, = vCard UID
    book: BookId,             // "local", "google:<konto>", "carddav:<konto>/<buch>"
    kind: Kind,               // Person | Organization | Group
    name: Name,               // prefix, given, additional, family, suffix
    display_name: String,     // FN, vom User überschreibbar
    nickname: Vec<String>,
    org: Vec<Org>,            // Firma, Abteilung, Titel, Rolle
    emails: Vec<Labeled<String>>,   // label: home/work/other + pref
    phones: Vec<Labeled<String>>,   // E.164 normalisiert + Originalschreibweise
    addresses: Vec<Labeled<PostalAddress>>,
    urls: Vec<Labeled<String>>,
    im: Vec<Labeled<String>>,
    birthday: Option<PartialDate>, // Jahr optional
    anniversary: Option<PartialDate>,
    photo: Option<PhotoRef>,  // Blob separat, nicht im Index
    notes: String,
    groups: Vec<GroupId>,     // Kategorien; Gruppe = Contact mit kind=Group
    extra: Vec<RawProp>,      // unbekannte vCard-Properties, werden beim Export zurückgeschrieben
    // Sync-Metadaten
    rev: u64,                 // Zeitstempel der letzten Änderung (vCard REV)
    sync: Vec<SyncLink>,      // pro Quelle: remote_id, etag, letzter Stand (Basis fürs Mergen)
    deleted: bool,            // Tombstone bis Sync bestätigt
}
```

Wichtige Entscheidungen:

- **`extra` bewahrt unbekannte Felder.** Sonst gehen beim Sync mit Google oder iCloud Daten verloren.
- **Mehrere Quellen pro Kontakt** (`sync: Vec<SyncLink>`) erlauben es, denselben
  Menschen aus Google und aus CardDAV zu einem lokalen Kontakt zusammenzuführen.
- **Telefonnummern** werden zusätzlich als E.164 gespeichert, damit Suche und Anruferkennung funktionieren.

## Kontaktgruppen (Familie, Freunde, Arbeit …)

- Ein Kontakt kann in **mehreren Gruppen** sein. Gruppen sind **Kategorien** (vCard `CATEGORIES`,
  entspricht Google-Labels und Outlook-Kategorien). Das ist der Standard.
- Jede Gruppe hat einen eigenen Eintrag mit `id`, Name, Farbe und Icon sowie optionaler
  Sortierung. Umbenennen oder Löschen wirkt auf alle Mitglieder. Beim Löschen bleiben die Kontakte erhalten.
- **Vordefiniert** sind "Familie", "Freunde", "Arbeit" und "Favoriten". Sie sind lokalisiert
  (de/fr/it/gsw/es/pl), lassen sich aber umbenennen oder ausblenden.
- **Systemgruppen** wie "Auto" (aus Mails gelernte Absender) und "Zuletzt hinzugefügt" sind schreibgeschützt.
  "Auto" taucht im Autocomplete auf, aber nicht in der normalen Kontaktliste.
- **Smarte Gruppen** sind gespeicherte Filter, z. B. "alle mit Geburtstag im nächsten Monat" oder
  "Firma = X". Sie werden bei Abfrage berechnet und nicht synchronisiert.
- **Verteilerlisten**: Eine Gruppe lässt sich in anyMail direkt als Empfänger eintragen
  (`Familie` → alle Mail-Adressen, jeweils die bevorzugte). Der Export als vCard-4-`KIND:group`
  mit `MEMBER` ist möglich, wenn der Zielanbieter es unterstützt.
- **API**: `groups()`, `create_group()`, `rename_group()`, `delete_group()`,
  `add_to_group(id, group)`, `remove_from_group()`, `list(filter: Group(id))`.
- **Sync**: CardDAV (`CATEGORIES`) und Google (`contactGroups`) werden auf diese Kategorien
  abgebildet. Bei Microsoft Graph sind es `categories`. Gruppen werden per Namen
  zugeordnet und bei Bedarf in der Zielquelle angelegt.
- **Migration**: Das alte Feld `group` aus anyMail wird zur ersten Kategorie des Kontakts.

## Speicherung

- Eine **vCard-Datei pro Kontakt**: `<Home>/.contacts/<book>/<uuid>.vcf`.
  So kann man sie von Hand lesen, sichern und per CardDAV/Git syncen.
  Der Home-Pfad ist noch zu klären.
- **Index** (Name, Mail, Telefon, Org → UID) in einer Datei, beim Start neu
  aufbaubar und damit nie die einzige Wahrheit. `libdb` ist eine Option, wenn
  LIKE-Suche reicht. Bei einigen 10 000 Kontakten ist ein einfacher
  Token-Präfix-Index im Speicher schneller.
- **Fotos** liegen in `<book>/.photos/<uuid>.jpg`, geladen nur bei Bedarf.
- Dateirechte 0700 pro User. contactsd bestimmt die UID aus dem Kernel, wie `keyringd` (`identity()`).
- Verschlüsselung at-rest ist in v1 nicht vorgesehen (Kontakte sind nicht Geheimnisse
  im Sinn des Keyrings). Das Dateiformat erlaubt es später.

## IPC-API (libcontacts)

```rust
let mut c = libcontacts::Contacts::connect()?;

c.search("mül", SearchOpts { fields: EMAIL | NAME, limit: 20 })?;  // Autocomplete
c.get(id)?;                  c.list(book, filter, page)?;
c.create(&contact)?;         c.update(&contact)?;     // optimistische Sperre via rev
c.delete(id)?;
c.find_by_email("a@b.ch")?;  c.find_by_phone("+41...")?;   // Anrufer-/Absenderauflösung
c.groups()?;                 c.add_to_group(id, group)?;
c.import(Format::Vcf, &bytes, ImportOpts { merge: MergePolicy::Ask })?;
c.export(Selection::All, Format::Vcf)?;
c.subscribe()?;              // Change-Events: Created/Updated/Deleted(id)
```

Das Protokoll bleibt zeilenbasiert wie bei keyringd (`tid\treply\tCMD\t...`). Größere
Nutzlasten (Import/Export, Listen) laufen über eine SHM-Region oder Datei in einem
privaten Temp-Verzeichnis statt über die Pipe.

## Zugriffskontrolle

- Neue Capability `contacts` in `Info.conf`, z. B. `capabilities=...,contacts`.
  Ohne sie lehnt contactsd ab (`Denied`).
- Zwei Stufen: `contacts` (lesen und schreiben) und `contacts-read`
  (nur lesen, z. B. searchd, Chat-Namensauflösung).
- Sync-Konten-Verwaltung (`add_account`) darf nur die Contacts-App und die Systemeinstellungen.
- Zugangsdaten und Refresh-Tokens liegen im **Keyring unter dem Namespace von contactsd**
  (`accounts/<id>`). Kontaktdaten und Exporte enthalten nie Secrets.

## Import / Export

| Format | Import | Export | Anmerkung |
|---|---|---|---|
| vCard 3.0/4.0 (`.vcf`) | ja | ja | Mehrere Karten pro Datei, Fotos als base64 oder URI, Zeichensätze (QUOTED-PRINTABLE bei 2.1 tolerant lesen) |
| CSV | ja | ja | Spaltenzuordnung im Dialog, Presets für Google-CSV, Outlook-CSV, Thunderbird |
| Thunderbird (`abook.sqlite`/LDIF) | v2 | – | Für den Umstieg gedacht |
| anyMail-JSON (`config/contacts_json`) | ja | – | **Einmalige Migration** beim ersten Start; danach nutzt anyMail libcontacts |
| Windows/Linux-Adressbücher | über vCard | über vCard | |

Beim Import gilt: **Dublettenerkennung vor dem Schreiben** (gleiche E-Mail, gleiche
normalisierte Telefonnummer, ähnlicher Name plus Firma). Der User wählt pro Treffer
Zusammenführen, Überspringen oder Neu anlegen. Dazu kommen die Optionen
"alle zusammenführen" und "Trockenlauf mit Bericht".

## Abgleich mit externen Diensten

### Provider (als Plugins hinter einem Trait)

```rust
trait ContactProvider {
    fn discover(&self, account: &Account) -> Result<Vec<RemoteBook>>;
    fn pull(&self, book: &RemoteBook, since: Option<SyncToken>) -> Result<Delta>;  // neu/geändert/gelöscht
    fn push(&self, book: &RemoteBook, changes: &[Change]) -> Result<Vec<PushResult>>;
}
```

| Provider | Protokoll | Auth | Delta-Mechanismus | Priorität |
|---|---|---|---|---|
| **CardDAV** (Nextcloud, iCloud, Fastmail, Synology, Radicale…) | RFC 6352, WebDAV `REPORT`, `sync-collection` (RFC 6578) mit Fallback auf ETag-Vergleich | Basic/App-Passwort, später OAuth | `sync-token` | **1**, deckt die meisten Selbsthoster ab |
| **Google** | People API (`people.connections`) | OAuth2 + PKCE, Scope `contacts` | `syncToken` | 2 |
| **Microsoft 365 / Outlook.com** | Graph `/me/contacts/delta` | OAuth2 (wie anyMail) | `deltaLink` | 2 |
| **LDAP** (Firmenverzeichnis) | LDAPv3 | Bind | nur lesend, periodischer Voll-Abgleich | 3 |
| **Thunderbird/Linux-Host** | über vCard-Datei | – | Datei-Watch | 3 |

Google verwendet bei CardDAV selbst OAuth. Die People API ist aber stabiler und liefert
Fotos und Gruppen sauber, daher nehmen wir sie.

### Sync-Algorithmus

1. **Pull**: Delta seit letztem Token holen. Ist das Token ungültig, gibt es einen Voll-Abgleich per ETag/UID.
2. **Match**: Remote-Eintrag → lokaler Kontakt über `SyncLink.remote_id`. Ohne Treffer
   greift Dublettenerkennung, im Zweifel wird nachgefragt.
3. **Merge**: Drei-Wege-Merge pro Feld mit Basis = zuletzt synchronisierter Stand
   (`SyncLink.base`). Listenfelder (Mail, Telefon) werden als Mengen gemergt.
   Echte Konflikte, also beide Seiten ändern dasselbe Feld unterschiedlich, lösen
   sich nach Policy: `newer-wins` (Standard), `remote-wins`, `local-wins` oder
   `ask`. Verlierer-Werte gehen in ein Konflikt-Log, damit nichts still verschwindet.
4. **Push**: lokale Änderungen mit `If-Match: <etag>`. Bei 412 gibt es erneut Pull und Merge.
5. **Löschungen**: Tombstones bleiben bis zur Bestätigung. Eine Löschung wird nur
   propagiert, wenn der Kontakt in dieser Quelle zuvor synchronisiert war.
   Schutz gegen Massenlöschung: Mehr als N % Löschungen in einem Lauf brechen ab und fragen nach.
6. **Modi pro Konto**: `read-only-import` (Standard beim ersten Einrichten, ungefährlich),
   `two-way`, `push-only`.
7. **Zeitplan**: beim Start, bei Netzwechsel, alle 15 min, sofort nach lokaler
   Änderung (entprellt). Läuft in einem eigenen Thread. Exponentielles Backoff, Fehler als Status im GUI.

### Sicherheit der Sync-Konten

- Nur HTTPS. Zertifikate werden geprüft, und es gibt keinen stillen Fallback auf HTTP.
- Tokens und Passwörter nur im Keyring. In der Konfiguration steht nur `keyring:v1` (wie bei anyMail).
- Client-IDs der OAuth-Anbieter kommen aus `/System/etc/contactsd/oauth.conf`,
  nicht aus dem Quellcode (wie `anymail/oauth.conf`). Dafür wird `oauth.rs` zu
  `libauth` extrahiert und gemeinsam genutzt.

## Integration in bestehende Apps

- **anyMail**: `AddressBook` wird durch `libcontacts` ersetzt (Autocomplete = `search`,
  "Absender lernen" = `create` in der Gruppe "Auto", getrennt von echten Kontakten).
  Einmalige Migration aus `config/contacts_json`, danach wird der Key geleert.
  `anymail-mcp` bekommt Tools `contacts_search` / `contacts_get`.
- **searchd**: abonniert Change-Events und indexiert Kontakte.
- **Chat/VoIP/Kalender**: Namensauflösung per `find_by_email`/`find_by_phone`, Geburtstage → Kalender.
- **Quick-Look/Dateimanager**: `.vcf` öffnet die Contacts-App mit Importdialog.

## Phasen

| Phase | Inhalt | Aufwand |
|---|---|---|
| 1 | `libvcard`, Datenmodell, `contactsd` + `libcontacts` (CRUD, Suche, Events), Rechte, Migration aus anyMail, anyMail umgestellt | ~1 Woche |
| 2 | Contacts-App (Liste/Detail/Gruppen), vCard- und CSV-Import/Export mit Dublettenerkennung | ~1 Woche |
| 3 | Sync-Engine mit **CardDAV** (erst read-only, dann two-way), Keyring-Anbindung, Konto-GUI | ~1,5 Wochen |
| 4 | `libauth` aus anyMail extrahieren, Google People und MS Graph | ~1 Woche |
| 5 | LDAP, Thunderbird-Import, Fotos-Optimierung, Anruferkennung, `searchd`-Anbindung | nach Bedarf |

Aufwände sind grobe Schätzungen.

## Offene Fragen

1. **Home-Pfad / Datenablage**: Wo liegt `.contacts` unter anyOS-User-Homes (und für Mehrbenutzerbetrieb)?
2. **Index**: Eigener In-Memory-Index oder `libdb`? Hängt von der Zielgröße ab (Hunderte oder Zehntausende Kontakte).
3. **Konfliktpolicy-Standard**: `newer-wins` ist praktisch, aber bei Uhren-Drift riskant. Alternative ist Feld-Merge mit Nachfrage.
4. **Google-OAuth-App**: Für den Scope `contacts` ist eine Verifizierung durch Google nötig. Das ist organisatorisch, nicht technisch.
5. **Gruppen**: Als eigene Kontakte (`kind=Group`, wie vCard 4) oder als reine Kategorien (wie Google-Labels)? Der Entwurf nimmt beides auf, mit Kategorien als Standard.
6. **Mehrere Bücher in der Suche**: Standardmäßig suchen alle Bücher, optional lassen sich Quellen für Autocomplete abwählen.

## Implementierungsstand

| Baustein | Pfad |
|---|---|
| Datenmodell, vCard 2.1/3.0/4.0, CSV, Merge, XML | `libs/libvcard` (Host-Tests: `cd libs/libvcard && cargo +stable test`) |
| Client | `libs/libcontacts` |
| Daemon | `system/daemons/contactsd` (`/System/etc/svc/contactsd`) |
| GUI | `apps/contacts` (Bundle-ID `com.anyos.contacts`) |
| ACL | `/System/etc/contactsd/acl.conf` |

**Abweichungen vom Entwurf**

- **Speicherort:** `/System/contacts/<uid>/cards/<uuid>.vcf` (Verzeichnis 0700, nur contactsd). Apps greifen
  ausschließlich über den Daemon zu. Der Home-Pfad ist damit nicht mehr nötig.
- **Rechte:** Statt einer `contacts`-Capability in `Info.conf` prüft contactsd die Bundle-ID des Aufrufers
  gegen `acl.conf` (`ro` / `rw` / `admin`, Standard `*=ro`). Eingebaut: `com.anyos.contacts=admin`,
  `com.anyos.anymail=rw`. Konten verwalten und Abgleich auslösen darf nur `admin`.
- **Gruppen:** Gruppen sind Kategorien nach **Namen** (vCard `CATEGORIES`), Farbe und Icon stehen in
  `groups.tsv`. Vorbelegt: Familie, Freunde, Arbeit. Favoriten sind ein eigenes Flag. Die Gruppe `Auto`
  ist in der Kontaktliste ausgeblendet. Smarte Gruppen und Verteilerlisten sind noch nicht umgesetzt.
- **Abgleich:** CardDAV mit ETag-Listing (`PROPFIND` Depth 1) und `addressbook-multiget`.
  `sync-collection` (RFC 6578) ist noch nicht umgesetzt. Das ist nur eine Optimierung für sehr große Bücher.
  Pro Konto landen alle gefundenen Bücher in einem lokalen Buch `carddav:<konto>`. Ein Kontakt hat
  höchstens eine Sync-Quelle. Beim Zusammenführen mit lokalen Kontakten hilft die Dublettensuche.
- **Basis für den Drei-Wege-Merge:** Der zuletzt synchronisierte Serverstand liegt in
  `<store>/.sync/<konto>/<id>.base`. Konfliktregel ist `newer-wins` anhand `REV`. Die Konflikte werden
  derzeit nicht in einem Log festgehalten.
- **Schutz:** Verschwinden mehr als 30 % (und mehr als 5) der synchronisierten Kontakte vom Server, bricht der
  Lauf mit einer Fehlermeldung ab. Nur `https://` ist erlaubt. Passwörter liegen im Keyring
  (`accounts/<uid>-<konto>` im Namensraum von contactsd). Ohne Keyring wird kein Konto angelegt.
- **Eigene Server-UIDs:** Passt die UID eines Servers nicht zum lokalen Dateinamen-Schema, bekommt der
  Kontakt eine neue lokale ID. Die Server-UID bleibt als `X-ANYOS-RUID` erhalten und wird beim Senden wiederhergestellt.
- **anyMail:** Das Adressbuch von anyMail (`apps/anymail/src/storage/contacts.rs`) nutzt contactsd,
  sobald der Dienst läuft. Die alte Liste aus confd wird beim ersten Start einmalig übernommen
  (Dubletten über die E-Mail-Adresse) und dann durch den Marker `migrated-to-contactsd` ersetzt.
  Der Autocomplete und der Adressbuch-Dialog sehen eine Zeile pro E-Mail-Adresse, Änderungen
  gehen sofort an contactsd, und `refresh()` lädt Änderungen aus der Contacts-App nach. Gelernte
  Absender landen in der Gruppe `Auto`. Läuft contactsd nicht, arbeitet anyMail wie bisher mit confd.
  Die Contacts-App kann zusätzlich eine exportierte `contacts.json` importieren.
- **Erster Start:** Die Contacts-App fragt einmalig (leeres Buch, Marker `<store>/.welcome`),
  ob Testkontakte angelegt werden sollen. Sie sind frei erfunden und decken Gruppen, Favoriten,
  mehrere Nummern, Adressen, Geburtstag, Notizen und eine Organisation ab.

**IPC (Zeilenprotokoll auf Pipe `contactsd`)**

`VER`, `LIST`, `GET`, `SEARCH`, `FIND`, `PUT`, `DEL`, `GROUPS`, `GSET`, `GDEL`, `GREN`, `IMPORT`, `EXPORT`,
`DUPES`, `MERGE`, `ACCT_LIST`, `ACCT_ADD`, `ACCT_DEL`, `ACCT_MODE`, `SYNC`. Antworten sind `ROW`/`GRP`/`ACC`/`DATA`/`DUP`-Zeilen,
abgeschlossen mit `OK` oder `ERR\t<code>`. Listen und Suchergebnisse enthalten keine Fotos. Kontakte immer
über `get()` laden, bevor man sie ändert und speichert.

**Noch nicht getestet:** Daemon, GUI und der Abgleich mit echten Servern wurden bisher nur kompiliert, nicht
unter anyOS ausgeführt. Getestet sind `libvcard` (15 Host-Tests) und die XML-Auswertung typischer
Nextcloud-/iCloud-Antworten.
