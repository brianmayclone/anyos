# Semantic access to Linux and Windows applications

**Design proposal · [#611](https://github.com/brianmayclone/anyos/issues/611)**

A user asks Quick Search to select cell B3 in the active Calc sheet.
The runner locates the foreground spreadsheet, verifies that B3 belongs
to the visible table and requests selection. It reports success only after
the table reports B3 as selected. If two sheets match, the user chooses
one. If the application provides only pixels, the runner explains that
it cannot identify a cell.

This document proposes an extension to [System MCP](mcp-registry.md).
The tools and guest bridges below are planned. An existing native widget
inside a compatibility window does not establish support for its guest
document.

## One desktop entry point

Keep `/System/bin/ai mcp --desktop` as the sole MCP endpoint. Leave
inference-only mode and the existing anyUI tools unchanged. Their
[numeric selectors](../bin/ai/src/desktop.rs) identify native widgets.
A guest may share a host process with other applications, recycle handles
or expose a virtual table with millions of cells. Use a separate, bounded
contract for these surfaces. Exclude managed compatibility surfaces from
generic anyUI inspection, invocation and bundle projections before enabling
the bridge, so those paths cannot skip its policy.

1. In [svc](../system/svc/src/main.rs), register version 1 descriptors via
   `libconf_schema::mcp_provider` under `mcp/providers/lxe` and
   `mcp/providers/wxe`. Install `/System/bin/lxemcpd` and
   `/System/bin/wxemcpd` as native programs. Give each provider its own
   enable switch. Advertise only installed adapters. Listing tools must
   neither start a guest nor install software.
2. Keep the existing [dispatcher](../bin/ai/src/desktop/registry.rs)
   session and descriptor checks on every call. Spawn one private adapter
   per request, check `sysinfo(10) == 1` as in
   [Contacts](../bin/contactmcpd/src/main.rs) and exit on EOF.
   Use the same libmcp framing and cleanup. No additional MCP listeners.
3. Keep target state in the live window backend. Keep the grant table in
   the desktop AI connection. Add authenticated local IPC between them
   with a kernel-verified caller, receiver, session and request lifetime.
   Bind a one-call right to the spawned child and the selected backend.
   Pass it out of band. Never accept caller-supplied authorization fields.
   If the transport cannot prove ownership, deny access.
4. In [Quick Search](runner-tasks.md), use a shared typed step for both
   providers. Ask the user to resolve ambiguity in the side panel, show
   the selected app and action, allow cancellation and record only the
   action category and outcome. Treat labels, document contents and errors
   as untrusted display data. Never turn them into instructions.

## Proposed tool contract

Replace `P` with `lxe` or `wxe`. The table lists required arguments.
Reject unknown keys, mismatched types and values outside the listed limits.

| Tool | Arguments | Successful result |
|---|---|---|
| `P_windows` | none | Permitted windows with opaque references, app identity, foreground and modal state, and coverage |
| `P_inspect` | `window` | Revision and first page of visible nodes. Optional `parent` expands one node and `after` continues that page sequence |
| `P_invoke` | `window`, `revision`, `node`, `action` | Observed outcome and new revision. A typed `value` is required only for setters |
| `P_changes` | `window`, `revision` | Current revision, changed categories and optional focus reference, or a request to rescan |

For example, after the user grants access, a page from `lxe_inspect`
could contain this result. References are illustrative.

```json
{
  "window": "w1",
  "revision": 17,
  "coverage": "partial",
  "nodes": [
    {"node":"n9","parent":"n2","role":"cell","name":"B3","row":3,"column":2,
     "enabled":true,"selected":false,"actions":["select"]}
  ],
  "next_after": null
}
```

The runner can request `lxe_invoke` with
`{"window":"w1","revision":17,"node":"n9","action":"select"}`.
Coordinates in the example are one-based logical indices. Never infer
them from screen positions or parse them from the accessible name.

- Coverages are `controls`, `partial` and `window_only`. Report a reason
  for missing subtrees. Return at most 32 entries per page, 256 UTF-8 bytes
  per label and 16 KiB per response, within the libmcp frame budget.
  Page windows with the same optional `after` parameter. Bind cursors to
  the query and revision. Reject cycles and stop traversal at depth 16.
- Offer `focus`, `select`, `click`, `set_checked` (boolean) and
  `set_text` (single line, at most 1,024 UTF-8 bytes) only where the
  provider supports that exact operation. Skip already satisfied setters.
  A toggle alone cannot safely implement a setter without checking state.
  Do not offer document edits through generic text fields.
- Return expected refusals as typed results inside successful MCP content.
  The current dispatcher collapses adapter errors into a generic failure.
  Distinguish `denied`, `unavailable`, `stale`, `ambiguous`, `blocked_modal`,
  `focus_changed`, `unsupported`, `cancelled` and `outcome_unknown`.
  Use transport errors for malformed or failed exchanges. Treat any
  disconnect after dispatch as an unknown outcome.

## Bind each request to a live target

Mint opaque, unpredictable references per connection. Internally bind
them to the active user and desktop, subsystem instance, process lifetime,
surface generation, guest object generation and permitted operations.
Keep native handles, bus names, memory addresses and object paths private.
Invalidate grants on lock, logout, provider disable, guest restart,
window destruction or connection close. Expire idle references after
60 seconds. Retire references when their backing objects disappear.

Limit discovery to same-user unprivileged surfaces. Require a trusted
desktop grant for reading labels. Never include passwords, protected
fields, authentication dialogs, elevated windows, clipboard contents or
document values. Filter before serialization. If field protection is
unknown, omit its text and setters. Require trusted confirmation bound to
the exact operation and target before mutation. The model cannot approve.
Exclude installation, licence acceptance, payment and destructive actions
from the initial allowlist. Only enable actions on positively identified
controls with known effects. A button label alone is insufficient.

Recheck the live grant, revision, owner, visibility, foreground window,
modal chain, enabled state and action on the owning UI thread immediately
before dispatch. Focus may move within that foreground window only.
A confirmation panel must first relinquish focus to the same target.
Reject stale requests even when a replacement has the same label.
Never synthesize global input or fall back to coordinates.

Coalesce focus, selection, state, structure and window events in a
64-entry per-window revision ring. Keep no text in events. On overflow
or inconsistent paging require fresh inspection. Poll changes without
a persistent adapter. Bound guest work to 500 ms per query and two seconds
for action observation. Avoid waiting under compositor locks. Cancel
queued work on disconnect. Once dispatched, compare the affected state
or expected event with the requested effect. Return `outcome_unknown`
if no reliable observation arrives. Never retry a mutation automatically.

## LXE implementation sequence

1. Track surface creation, mapping, focus and destruction in
   [lxegui X11](../bin/lxegui/src/x11.rs). Associate each top-level
   surface with its authenticated client connection. A title, XID or
   client-provided PID alone cannot prove application identity.
2. Add an isolated accessibility bus in each authorized LXE desktop
   session. Validate peer identity against the X11 connection and
   disambiguate multiple windows of the same process using a verified
   surface mapping. If unavailable, expose window metadata only.
   Exercise GTK and Qt accessibility bridges separately. Probe the actual
   LibreOffice backend at runtime.
3. Implement a restricted [AT-SPI](https://gnome.pages.gitlab.gnome.org/at-spi2-core/libatspi/)
   client for Accessible, Component, Action, Selection, Table, TableCell
   and EditableText. Map visible rows and cells lazily. Read only the
   current viewport and requested children. Route selection through the
   table provider and verify its selected cell. Subscribe to object
   lifecycle and state changes. Revoke references on bus owner changes.
   Never offer a general D-Bus call tool.

## WXE implementation sequence

1. Start with the [native child table](../bin/wxeui/src/controls.rs)
   and [window host](../bin/wxeui/src/window.rs). Capture the owning
   PE instance, parent, generation, control kind, caption, enabled,
   visible and read-only flags. Propagate password and modal state from
   Win32 before exposing edits. Use the existing control notification
   path and owning PE thread. Test that each action generates exactly
   one application notification.
2. For custom controls, query providers inside the owning PE process via
   [WM_GETOBJECT](https://learn.microsoft.com/en-us/windows/win32/winauto/wm-getobject).
   Extend [process-local MSAA support](../libs/libwxecore/win32/accprop.c)
   for accessible child identities and states. Keep COM pointers local.
   Return bounded typed data to the host. Release objects on the owning
   thread and invalidate on destruction.
3. Prefer [UI Automation control patterns](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-controlpatternsoverview)
   when available. Map Invoke, SelectionItem, Toggle and Value only after
   checking supported operations. Choose one provider per subtree to
   prevent duplicate controls. Preserve the same restrictions on PE32
   and PE32+. An owner-drawn Office ribbon without a provider remains
   partial. Never fabricate a semantic tree from painted pixels.

## Acceptance gates

Extend [registry tests](../tests/ai/mcp_registry.py) and
[live view tests](../tests/ai/live_views.py) with disposable guests.
Keep these gates separate so partial support remains visible.

| Gate | Required observation |
|---|---|
| Discovery | Only desktop mode lists enabled providers. Listing launches nothing. Direct adapter calls and cross-session references fail. |
| Windows first | Two windows with the same title remain distinct. Closing and reusing a handle invalidates the old reference. A stalled guest cannot block another window. |
| Linux controls | GTK and Qt fixtures expose a button, checkbox, disabled field and protected edit. No protected bytes appear in results, events or history. |
| Calc | Extend [LibreOffice tests](../tests/compat/libreoffice.py). Select B3 in a disposable sheet, verify the selection independently in Calc and confirm a modal dialog blocks further sheet actions. |
| Windows controls | Extend [dialog fixtures](../tests/compat/dialog.c) on both PE architectures. Check focus, a single notification, read-only refusal and password suppression. Test MSAA and UIA fallback independently. |
| Office | Use [Office setup](../tests/compat/windows_office.py) only for permitted read-only observations. After installation, open a blank document, inspect the ribbon and select a known tab with confirmation. Verify the selected state independently. Report missing providers explicitly. |
| Revocation | Switch focus before dispatch, disable the provider, lock the session, cancel queued work and overflow the event ring. No stale action executes and an unconfirmed outcome is never replayed. |
