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
`tests/anymail/unified.py` checks ordering across time zones, MIME bodies, reply account selection after switching or removing
a mailbox, and unchanged stored flags
using the anyOS mail database on a disposable disk.

The same guest probe runs a synthetic Exchange listing without a server.
The database rejects item 20 of 21 at the first ID map checkpoint. After
reopening the map and folder, only item 20 should need another fetch.
A separate account rejects a flag change combined with a removal. The
probe checks both originals before retrying and verifies that the next
message gets a higher UID than the removed one.

### Optional PDF round trip

```sh
cargo +stable test --manifest-path apps/anymail/tests/host/Cargo.toml --features pdf printing::pdf
```

These tests pass a synthetic message through the anyMail print callback,
the system PDF writer and the PDF reader. Triangle widths identify individual
characters on each page. The tests check the original text after a selection
change, a page break, a single-page range and an empty range. The dialog,
font outlines and print service are simulated. No printer is contacted.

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

### Sample mailboxes in an offline guest

For the first-run check, start anyMail in a fresh profile and choose
the local sample inbox. Open Lena Vogt’s message and save its schedule.
Compare the saved bytes with the German or English fixture in
`sample_mail.rs`. Reopen the same profile to check that the original
language and message IDs survive a change of desktop language.

The older reader checks below use the separate language fixture.
Use a legacy test profile or start `testmaild` without arguments in a
disposable guest before adding the test account. Keep that guest separate
from first-run tests. The three historical messages exercise inline PNGs,
apostrophes, accented characters and attachment handling.

### Reader zoom and PDF output in an offline guest

Use the local test mailbox with two messages that have visibly different
subjects and bodies. Keep the display scale and window size fixed.

1. Open the welcome message in a tab. Capture the body at its original
   size. Choose View → Zoom In and check that the text grows. Choose
   Actual Size and compare the body with the original capture.
2. Choose Zoom Out four times. Switch to the mailbox and back. The
   preview should retain its own zoom and the tab should still be at
   60%. Compare with four Ctrl+- steps from 100%. Reset with Ctrl+0.
3. Choose File → Print… in the welcome tab and save a PDF. Close the
   tab and repeat with the Klingon message. Check the subject and body
   on each rendered page to catch printing the previous selection.
4. Print the welcome message from a separate reader window with Ctrl+P.
   Print the Klingon message from its tab with Ctrl+P. Use fresh output
   names and the same page settings. Compare each rendered page with
   the menu output for that message. The two messages must differ.

### Save an attachment from the active tab

In a fresh offline test mailbox, preview the welcome message without
selecting any attachments. Press Enter to open it in a tab. Select only
`anyos-kurzanleitung.txt` in the tab and choose Message → Save Attachment.
The dialog must suggest the selected name even though the preview has
no selection. Save to an empty folder. Compare the file byte for byte
with the welcome message's `attach_text` in testmaild, including CRLF
and UTF-8 characters. Neither inline PNG should have been written.

### Export the message visible in the reader

Use the offline test mailbox. Keep the welcome message open in a tab.
Switch back to Mailbox with Ctrl+Tab, select the Klingon message and
wait for its preview. Switch to the welcome tab without changing the
mailbox selection. Choose Message → Export Message and check that the
suggested name comes from the welcome subject. Save as `active.eml`.
Return to Mailbox and repeat with the Klingon preview as `mailbox.eml`.

After closing anyMail and syncing the guest, compare each export with
the corresponding stored INBOX message. For the chunked store, join
the Base64 chunks in numeric order for that UID and decode the result.
Compare the complete byte sequences, including headers, CRLF, MIME
boundaries and attachments. A comparison of displayed text alone can
miss a change to the original message. The two exports must differ.

### Open the visible tab in a window

Open the welcome message in a tab, switch to Mailbox and preview the
Klingon message. Return to the welcome tab. Choose Message → Open in
New Window. The welcome tab should close and a separate window should
show the welcome message with its three attachments. Close that window.
The mailbox should still show the Klingon message. Repeat the command
from Mailbox and check that the new window shows the Klingon message
with its emblem. Open the welcome message in a tab again and repeat
the switch to the Klingon preview and back. Use the tab's window button
this time. Compare both the window content and the remaining mailbox
selection with the menu result.

With the welcome message selected in the mailbox, right-click the
unselected Klingon row and choose Open in New Window. Check the emblem
and subject in that window. Closing it must leave the Klingon row
selected in the mailbox without creating a tab.

### Mailbox shortcuts with a reader tab in front

In a fresh offline test mailbox, open the welcome message (UID 1) in a
tab. Switch to Mailbox and select the Klingon message (UID 3). Leave
UID 2 unread. Return to the welcome tab. Use mouse clicks for all tab
changes to keep keyboard focus traversal out of this check.

1. Press S, U, J, K, Down, Up, Enter, A and Delete separately. After each key,
   verify that only the original reader tab and Mailbox exist. Switch to
   Mailbox, check UID 3 is selected and return. Neither UID 1 nor UID 3
   should gain a star or become unread. UID 2 should remain unread.
   Verify all three messages stay in INBOX with their original UIDs.
   Neither Archive nor Trash should receive a copy.
2. In Mailbox press S, then U. Verify UID 3 gains a star and becomes
   unread. J should select and read UID 2. K should select and read
   UID 3 again, keeping its star.
3. Focus the search field and type `sujk`. Verify the four characters
   appear as text and all three messages keep their flags.

### Conversation depth in search results

Use three offline messages with increasing dates and distinct subjects.
Link the second to the first via In-Reply-To. Give the third only a
References header containing the first and second IDs in that order.
Include a word from each of the first two subjects near the end of the
other message's body, outside its preview.

1. In Wide and Classic layouts, check that the messages appear in order
   at depths 0, 1 and 2. Search for the third subject alone. Its row
   should have no reply prefix.
2. Select Entire Message in the search field and try both shared words
   in turn. In both cases the first message should end up above the second,
   with only the second indented.
3. For a search spanning several timer ticks, select a header match
   before its parent arrives. After grouping, check that the marked row
   and preview still refer to the same account and UID.

### Conversation order across time zones

Use four offline messages in one inbox. Give each a different subject
and Message-ID. Insert them in the following order.

| Sender | Date | Link |
| --- | --- | --- |
| Root | 2 Jan 2026 00:15:00 +0200 | None |
| Child | 1 Jan 2026 22:15:00 +0000 | In-Reply-To names Root |
| Other | 2 Jan 2026 01:30:00 +0200 | None |
| Leaf | 1 Jan 2026 19:00:00 -0500 | References names Root then Child |

Leaf is the newest message in UTC. Its thread should come first.
Select Root and press J three times. Verify each preview in order
(Root, Child, Leaf, Other). Root and Child represent the same instant.
Search for Leaf by subject alone and check that its reply arrow disappears.
