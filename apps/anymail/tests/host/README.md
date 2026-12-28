# anyMail parser regression tests

Run production mail parsers on the host without anyOS libraries:

```sh
cargo +stable test --manifest-path apps/anymail/tests/host/Cargo.toml
```

The suite covers RFC 2047 whitespace, UTF-8 headers, MIME multipart bodies,
quoted-printable text, binary base64 attachments and truncated malformed input.
Sources are included directly from the application; no parser copies are used.

The unified inbox tests use two local accounts with identical UIDs and
Message-IDs. They cover filtering, account reordering and removal, and
read and star flags. The separate offline guest test in
`tests/anymail/unified.py` checks MIME bodies, reply account selection after switching or removing
a mailbox, and unchanged stored flags
using the anyOS mail database on a disposable disk.

### Offline checks in the application

Use a disposable guest with two local accounts in order A, B. Give each
INBOX a different message with UID 42 and the same Message-ID. Put a
shared search term only in the bodies, after the preview. Use separate
subjects and body markers to identify the copies. Never send a message.

1. In Unified Inbox, select A. Verify its body and open Reply from the
   preview. The sender must be A. Discard the draft.
2. Open A in a tab. Switch the mailbox to B and return to the tab.
   Check the sender from the tab header, then detach the tab with Open
   in Window and repeat. Remove A from the disposable configuration.
   Reply must not compose from B. Restore the fixture before continuing.
3. Mark A unread with U and sort by subject. A must remain unread and B
   unchanged. Repeat with Ctrl-deselect. Reload and verify neither stored
   index changed. Combined-view flags currently last only until reload.
4. For #520, show three rows A, B and C. Select A, Ctrl-click B twice
   to add and remove it, then Ctrl-click C. A and C must remain selected
   even though deselecting B cleared the preview. Toggle the star and
   check that only A and C change in the combined view.
5. For the DataGrid range anchor tracked in #2496, put X before A, B
   and C. Select X and filter it out. Shift-click B, then Shift-click C.
   Expect B alone after the first click and B and C after the second.
   A must stay unselected. Repeat with the same visible order after
   sorting. Use the same DataGrid library for both runs.
6. Snooze A in its own INBOX. Search both bodies in Unified Inbox. Wait
   for the scan to finish. Only B should appear. Unsnooze A and rerun
   the search. Both copies should appear and open their own bodies.

### Compose window and blind copies

Use a disposable offline guest and local accounts with example.invalid
addresses. Never send a message. The host test checks the draft and
outgoing MIME representations without opening a connection.

1. With one account, open a new message. Expect To, Subject and the editor.
   With two accounts, also check the From selector.
2. Click To to show Cc and Bcc. Use Ctrl+Shift+C and View to hide and
   reopen empty fields. Enter a blind recipient. Both fields must stay
   visible when toggled again.
3. Enter a subject. Check the window title, save the draft, close it and
   reopen it from Drafts. Verify that Bcc is still visible and populated.
4. Reply and Reply All to a message with a second recipient. Check that
   the copy appears automatically only for Reply All. Forward a message
   containing a text attachment and check its name and size.
5. Check the Format toolbar and the Message menu at small window sizes.
   Repeat with a long German subject in both themes and at 100%, 150%
   and 200% scale.
