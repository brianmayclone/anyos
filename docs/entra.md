# Microsoft Entra in anyOS

Die Bibliothek `libentra` verbindet native anyOS-Anwendungen mit Microsofts Identitätsplattform. WXE ist dafür nicht erforderlich. Ein Administrator muss zunächst eine eigene öffentliche Clientanwendung in Microsoft Entra registrieren. anyOS liefert keine Microsoft-Registrierung mit.

## Registrierung

1. Im Microsoft Entra Admin Center eine App für die gewünschten Kontotypen registrieren. Die Plattform **Mobile und Desktopanwendungen** und die [Loopback-Umleitung](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url) `http://localhost` wählen. Der Client verwendet einen freien lokalen Port.
2. Nur die benötigten delegierten Microsoft-Graph-Berechtigungen freigeben. Mail benötigt `Mail.ReadWrite` und `Mail.Send`, Kalender `Calendars.Read`, Kontakte `Contacts.Read`. Zur Erneuerung dient `offline_access`.
3. Die öffentliche Anwendungs-ID als `client_id` in `/System/etc/accounts/entra.conf` eintragen. Das folgende Beispiel enthält einen Platzhalter.

```ini
client_id=<Anwendungs-ID im GUID-Format>
tenant=organizations
```

Für einen einzelnen Mandanten dessen GUID verwenden. Möglich sind auch `common`, `organizations` und `consumers`, soweit durch die Registrierung zugelassen. Die benutzerspezifische Datei `$HOME/.accounts/entra.conf` hat Vorrang. Bestehende Installationen können weiterhin `microsoft_client_id` in `/System/etc/anymail/oauth.conf` verwenden. Eine fehlerhafte vorrangige Datei blockiert die Anmeldung. Für einen öffentlichen Client gehört kein geheimer Schlüssel in diese Dateien.

## Anmeldung und Grenzen

Die Anmeldung öffnet den Systembrowser. Die Bibliothek führt den [Autorisierungscodefluss mit PKCE](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow) aus und akzeptiert die Antwort nur lokal mit passendem Anfragestatus. Beim gemeinsamen Login fordert `Provider::MicrosoftServices` nur die ausgewählten Dienste an. Der Kontendienst fordert anschließend mit `service_token` pro Dienst einen eigenen Zugriff an. Diese Funktion umgeht den lokalen Token-Cache und lehnt Antworten mit fehlenden oder zu umfangreichen Zugriffsrechten ab. Der Aufrufer muss erneuerte Aktualisierungstoken im Schlüsselbund sichern.

Für einen lokalen Exchange Server bietet anyMail EWS über HTTPS mit Benutzername und Passwort an, sofern der Server diese Authentifizierung erlaubt. NTLM und Kerberos sind hier nicht implementiert. Für Microsoft 365 ist Graph vorgesehen. Der ältere EWS-OAuth-Zugang in anyMail ist auf den festen Exchange-Online-Endpunkt beschränkt.

Die Parser- und Berechtigungstests benötigen kein Microsoft-Konto. Die Prüfung mit einer echten Entra-Registrierung, einschließlich MFA, bedingtem Zugriff und Token-Erneuerung, steht aus.

```sh
rustc +stable --edition 2021 --test libs/libentra/tests.rs -o /tmp/anyos-entra-tests
/tmp/anyos-entra-tests
```

## Nutzung in Mail und Kontakte

**Mail** bietet über die Kontowahl für Microsoft 365 oder über **… → Internet Accounts** Zugriff auf die zentrale Anmeldung. Bereits eingerichtete lokale Konten bleiben erhalten. Mail prüft die freigegebenen Postfächer beim Programmstart, beim Abrufen und alle 30 Sekunden. Während der Einrichtung erfolgt die Prüfung alle fünf Sekunden. Die Anwendung fordert für Graph beim Kontendienst einen dienstgebundenen Zugang an. Sie schreibt die zentrale Kontokonfiguration weder in das lokale Kontenregister noch in JSON-Exporte. Ein Widerruf sperrt neue Anforderungen beim Dienst. Der Zugriff auf bereits lokal gespeicherte Nachrichten wird dabei nicht gelöscht. Nach einem erfolgreichen Abgleich verschwinden entzogene Postfächer aus der laufenden Ansicht. Bei einem Ausfall des Kontendienstes bleibt der letzte Stand erhalten. Bereits geöffnete Entwürfe behalten ihre ursprüngliche Absender-ID.

**Kontakte** zeigt unter **Accounts & Sync** einen eigenen Bereich für Microsoft 365. Die Anwendung fragt die [Kontakte des Standardordners](https://learn.microsoft.com/en-us/graph/api/user-list-contacts?view=graph-rest-1.0) im Hintergrund ab. Sie zeigt die Einträge schreibgeschützt im Arbeitsspeicher an. Lokale Adressbücher bleiben erhalten, lokale Kontakte mit derselben E-Mail-Adresse haben Vorrang. Einträge ohne E-Mail werden zusätzlich anhand ihrer Telefonnummer abgeglichen. Der Export und die Bearbeitung über den lokalen Kontaktdienst bleiben auf dessen eigene Daten beschränkt.

Kontakte prüft die Freigabe bei jedem Start, während des Betriebs alle 30 Sekunden und nach jedem vollständigen Abruf. Bei Widerruf oder einem Fehler des Kontendienstes entfernt die Anwendung die betroffenen Microsoft-Einträge aus der Ansicht. Ein laufender Abruf kann die Prüfung verzögern. **Sync now** startet einen vollständigen Abruf, der sonst alle zehn Minuten stattfindet. Pro Konto und Abruf gilt eine Obergrenze von 100 Seiten und 10.000 Einträgen. Unvollständige Adressbücher werden verworfen. Die Offline-Tests verwenden ausschließlich lokale Testdaten.

```sh
rustc +stable --edition 2021 --test apps/contacts/graph_tests.rs -o /tmp/anyos-contacts-tests
/tmp/anyos-contacts-tests
```
