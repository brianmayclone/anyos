# Calendar (`apps/calendar`)

Calendar opens in month view. Use the sidebar to jump to a date, review upcoming events or search across calendars. Switch to Day, Week or Agenda to plan at a different scale.

## Microsoft 365

Open **Settings → Profile → Internet Accounts** and enable Calendar. The same account can also supply Mail and Contacts. See [Microsoft Entra setup](entra.md) for registration requirements.

Calendar reads the primary calendar through Microsoft Graph. It refreshes account membership every 30 seconds when idle and on manual sync. Removing the permission drops the corresponding local calendar on the next successful membership check. The event cache spans 90 days before today through the next 366 days. A failed page leaves the previous complete event list intact. This integration is read-only. Offline tests cover page handling and account permissions. Live sign-in still requires a registered client.

## Interaction (custom canvas in `view.rs`)
- Drag on empty grid / all-day strip / month cells: create event (click = 1 h event). Editor opens; Cancel discards.
- Drag event body: move (cross-day, 15 min snap). Drag top/bottom edge: resize. Edge auto-scroll.
- Month and all-day strip: drag moves by whole days.
- Recurring events: dragging, saving or deleting an instance asks **This event** / **All events**. "This event" writes a
  `RECURRENCE-ID` override (moved/edited) or an `EXDATE` (deleted) into the series' resource. An already moved
  instance is edited directly. Not supported: "this and following".
- Keys: Ctrl+←/→ prev/next, Ctrl+T today, Ctrl+N new, Ctrl+1..4 views, PgUp/PgDn/Home scroll, F5 sync, Esc cancel drag.

## Data
`$HOME/.calendar/calendar.json`. **Passwords and OAuth refresh tokens are kept in the keyring** (`keyringd`, record
`calendar/<id>/secret`), never in that file; older plaintext passwords are moved there on first start. If keyringd is
unavailable the secret only lives in memory for that session. Times are local minutes since epoch; the
system time zone (`anyos_std::timezone`) converts UTC timestamps. Events keep their original `TZID` on write-back.

## Sync (`sync.rs`, `caldav.rs`)
- **CalDAV** (iCloud app password, Nextcloud, Fastmail, Radicale…): discovery from server/principal/collection URL,
  ctag check, REPORT calendar-query, PUT (`If-Match`/`If-None-Match: *`), DELETE. Local edits win over server (LWW).
- **ICS/webcal subscription**: read-only, re-downloaded every sync. Auto-sync every 5 min.
- **Google Calendar** (type "Google Calendar"): OAuth 2.0 authorization code + PKCE with a loopback redirect
  (`oauth.rs`, same approach as anyMail), then CalDAV at `apidata.googleusercontent.com` with a Bearer token.
  The access token is refreshed on the sync thread. You need your own OAuth client (Desktop app) from the Google Cloud
  console with the *CalDAV API* enabled; put it in `$HOME/.calendar/oauth.conf` (or `/System/etc/calendar/oauth.conf`,
  falling back to `/System/etc/anymail/oauth.conf`):
  ```
  google_client_id=...apps.googleusercontent.com
  google_client_secret=...
  ```
  Status: the flow is implemented against Google's documented endpoints but has not been run against Google itself.
- Not supported: VTIMEZONE database (non-local TZIDs are shown as local time), "this and following" edits, invitations.
- Unknown VEVENT lines (ATTENDEE, VALARM, …) and unmodelled RRULEs are preserved on write-back.

## Testing
Pure logic (`date`, `model`, `ics`, `xml`, `caldav`) has no OS dependencies; unit tests run on the host by
including the files with `#[path]` in a scratch crate (`cargo +stable test`). Build only this app:
`cargo build -p calendar --release --target x86_64-anyos-user.json --target-dir build/user-target -Zbuild-std=core,alloc -Zbuild-std-features=compiler-builtins-mem`.
