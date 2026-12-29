# Surf application return proposal (#2523)

This is a proposed interface for a guest test. Surf currently has no
agreement with the system for delivering a custom URI to a verified app.

## Callers

| Caller | Current path | Role in the first test |
| --- | --- | --- |
| [Calendar](../../apps/calendar/src/oauth.rs) | Opens Surf with a provider URL and listens on IPv4 loopback. | Preserve HTTP navigation to its listener. |
| [anyMail](../../apps/anymail/src/oauth.rs) via [libentra](../../libs/libentra/src/lib.rs) | Opens a short local entry URL. The listener handles the provider redirect. | Preserve both local HTTP steps. |
| [AXE](../../bin/axe/src/session.rs) and [MXE](../../bin/mxe/src/desktop.rs) | Forward HTTP(S) links to Surf. | Opening a link alone grants no return route. A future adapter must identify the individual guest app to the system. |
| [Markdown viewer](../../apps/mdview/src/render.rs) and [terminal](../../system/utilities/terminal/src/pointer.rs) | Launch Surf from a link. | Ordinary navigation with no pending return. |

Use two synthetic native applications for the first positive and negative
cases. No account or provider connection is needed. A process that opens
a URL is not necessarily the intended recipient.

## Ownership and lifetime

1. The initiating app requests a return through the system. The system
   identifies the caller and checks the installed recipient and its
   registered return address. It obtains the user's choice. The browser
   has no authority to name a program or infer one from a file association.
2. On approval, the system gives Surf an opaque reference for one operation
   and the expected return destination over a private channel. Associate it
   with the new top-level tab. Never expose the reference to JavaScript,
   an address, launch arguments, history, session restoration or diagnostics.
   Ordinary links and newly opened tabs start without this association.
3. For the first test, accept only a top-level HTTP redirect to the
   agreed custom destination. Match the complete registered destination
   before accepting the separate result fields. Reject malformed or
   ambiguous destinations. Preserve the result bytes without reconstructing
   the query. Leave normal HTTP(S) redirects on their existing path.
4. Surf submits the reference and the return to the system once. The
   system checks the live operation, recipient identity, registration and
   user choice again and consumes the operation as part of delivery.
   Return only an outcome to Surf. If the recipient changed or the outcome
   is uncertain, offer a fresh start. Never retry a delivery automatically.
5. Closing the tab, cancelling, leaving the flow or expiry invalidates the
   operation. A reload of the initiating page cannot create a new operation.
   The receiving app remains responsible for validating its own result.

The system team still needs to define the authenticated channel, recipient
identity and selection rules. Keep this path disabled until those pieces
and the end-to-end checks are available.

## Surf integration points

[Document redirects](../../apps/surf/src/http.rs) currently resolve
`Location` inside the fetch loop. For a participating document, return a
distinct result to the UI before resolving a custom destination as an HTTP
address. Do not send it to the network, downloads or browser history.
Use the originating tab and the current [navigation generation](../../apps/surf/src/tab.rs)
when consuming the result. A tab index can change when a neighbour closes.

[Script navigation](../../apps/surf/src/script_run.rs) also resolves URLs.
It must not become an alternative way of submitting returns. Keep
subresources, frames, downloads and popup messages outside the initial
contract. A handoff from a separate sign-in window needs an explicit
decision about ownership before it can be supported.

## Guest acceptance

Run the [recipient checks](README.md#returning-to-an-application-2523)
and the following tests with synthetic values. Record only outcomes and
counts per app. Check the browser, system and receiver independently.

| Sequence | Required observation |
| --- | --- |
| Open unrelated links from two callers, then start a confirmed return | Only the confirmed tab has a pending operation. |
| Close a preceding tab while the redirect is in flight | The original tab can complete once. The shifted index cannot change the recipient. |
| Cancel or replace the navigation before its response arrives | The stale response causes no delivery. |
| Open a second window and reload it | Its navigation cannot consume the first tab's operation. |
| Return an encoded plus and repeated fields | The selected app sees the exact synthetic bytes once. No other app receives them. |
| Recipient disappears after confirmation or delivery status is lost | No fallback launch, replay or automatic second delivery. |
| Repeat the existing loopback and popup tests | Browser callbacks and origin-checked messages keep working independently. |

### Concurrent returns and application lifetime

Use the same custom scheme for A and B. Keep A running as a
`single_instance` application and start B cold. The
[launch path](../../kernel/src/syscall/handlers/process.rs) can reuse an
existing instance. Count activation, process start and acknowledged
receipt separately.

1. Confirm A and then B in separate tabs. Present each result against
   the other tab's operation in the test harness. Both must be refused
   without consuming the two correct operations.
2. Finish B and then A. Require exactly one acknowledgement from each
   intended receiver and no delivery to the other. Check the Dock and
   process arguments for the absence of the synthetic result.
3. Start another operation for A. Reinstall A at the same path with
   the same app ID before returning. The previous choice must expire.
4. Repeat with logout and with a failed cold start. Neither may trigger
   selection of a replacement recipient.

Proposed responsibilities are a one-time choice in the session UI,
an installation generation supplied by Store or apkg, and a receiving
channel bound to the selected running instance. Verify their availability
with the system owners before implementing the browser side.

### Local trace checks (#2523, #2760)

Run `python3 -B tests/browser/test_app_return.py -v` to test the
[acceptance checker](app_return_cases.py) with synthetic observations.
These tests exercise the checker alone. The guest adapter and the system
service remain open.

Start each case with fresh apps and tabs. A future adapter should drive
the named actions and report *changes since the previous action* from
each observer. Use one row per action, then a final row after draining
pending events. Missing observers must fail the run. Never substitute
empty counts for an unavailable observer.
Use `None` for the whole row if any observer is unavailable. The empty
`Observation()` means all observers reported no activity. For a held
redirect the return action releases the response after the tab change.

* The browser records whether it refused the operation locally or
  submitted it. The session records selection and the delivery outcome.
  These cases propose that the system detects installation changes
  on submission. The browser rejects foreign tabs and consumed operations.
* Record launches and activations separately. Each app independently
  compares received bytes with the two synthetic values. Record one
  match label or mismatch per receipt. Include duplicates in order.
* To test a lost acknowledgement, drop the session reply after the app
  recorded receipt. The browser sees an unknown outcome. The app must
  still report exactly one receipt across the run.

Check arguments, Dock, logs and saved history separately. The trace
contains no return values and cannot establish their absence elsewhere.

### Operation references and receiver readiness

In the adapter, `return 1 T2` means that T2 presents the reference issued
for operation 1 in T1. Both operations may use an identical destination.
Surf checks the tab association. Only the receiver can validate the result
contents. Test the reference mismatch at the adapter boundary without
making references available to page scripts.

The `ready` list records per-operation receiver readiness separately from
process activation and receipt. An independent restart alone adds no ready
event for the old operation.

Two more cases separate installation identity from process lifetime.

* Start B successfully, then stop it before the receiver signals readiness.
  Record one successful start, failed delivery, and zero receipts. Repeating
  the return must leave B stopped.
* Stop A after the choice and restart it independently from the same
  installation. Count that restart separately. Do not activate or deliver
  to the replacement process on the strength of the old choice.

A process lookup only describes one instant. The system needs to bind
receipt to the intended running instance for the duration of delivery.

For each step the adapter also collects an ordered `timeline` from the
process observer and the receiver. Record the initial binding of running
A, the actual starts and exits under test, and readiness and receipt for
each operation. Label observed instances in order of first appearance
within the case (`A1`, `A2`, `B1`). Preserve the label for the same
instance. Assign a new one only when an independent observer confirms
a new lifetime, even if a numeric thread ID is reused.

Use observed event order. Do not construct this list from the expected
steps or the launch and receipt counts. If order or lifetime cannot be
established, report a missing observation. For example, a successful
start followed by silence cannot establish that B exited.
