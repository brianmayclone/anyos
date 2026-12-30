# System MCP application registry

Run `ai tools --desktop` to inspect the catalog, or connect a local MCP
client to `/System/bin/ai mcp --desktop` in the active user's session.
All desktop and application requests use this one stdio endpoint.
The plain `ai mcp` mode intentionally keeps personal and desktop tools
out of inference-only connections.

See the [LXE and WXE semantic access proposal](mcp-compatibility.md) for
planned guest window discovery, control inspection and confirmed actions.

## Contacts

The address-book service registers the
[Contacts descriptor](../apps/contacts/mcp.json) in confd. Listing tools
reads metadata only. The first call to `contacts_search` with
`{"query":"Example","limit":5}` starts a private `contactmcpd` process.
Use `contacts_get` with `{"id":"…"}` to retrieve a single summary.
Results contain the identifier, display name, primary email and primary
phone. The adapter sends no notes, photos, sync credentials or UID overrides.

Each call uses a fresh pair of pipes and a separate process running as the
caller. Concurrent clients do not share requests or a contact cache. The
adapter exits on EOF. The client closes its pipes and reaps a slow child
after a failed exchange. Standard MCP frame limits and the 60-second
response deadline apply. No external socket or background adapter is
installed. The address book itself continues to run as `contactsd`.

## anyMail

[Quick Search](runner-tasks.md) uses four tools from the
[anyMail descriptor](../apps/anymail/mcp.json). System MCP starts
`mailmcpd` on demand in the signed-in user's session.

| Tool | Input | Result |
|---|---|---|
| `mail_create_local` | Email address | Creates a local profile after confirmation. No provider connection or outgoing mail. |
| `mail_show_account` | Email address | Opens the saved profile in anyMail. |
| `mail_recent` | Limit from 1 to 20 | Returns locally cached inbox previews and message IDs. Quick Search requests up to ten. |
| `mail_show_message` | ID returned by `mail_recent` | Opens the selected cached original in anyMail. |

The desktop picks the message ID from the selected row. Model output can
select a preview sentence by number. Treat all email content as untrusted
data and keep it out of tool instructions.

[![Quick Search displays a two-line inbox request](../assets/screenshots/anyos-mcp-search.png)](runner-tasks.md)

## Registering another application

1. Ship a native adapter under `/System/bin` with a lowercase ASCII
   alphanumeric name ending in `mcpd`. Implement the tool handlers with
   libmcp. Validate arguments and the caller's session in the adapter.
   Check `SYS_SYSINFO(10) == 1` before serving. This verifies a direct,
   same-UID parent whose kernel image is the native system AI executable.
2. Have the trusted installer or system service register a versioned
   `libconf_schema::mcp_provider` manifest in the system hive. Use namespace
   `mcp/providers/<app>`, boolean `enabled` and string `descriptor`.
   The descriptor is a JSON object with `daemon` and a `tools` array of MCP
   descriptors. Tool names have the form `<app>_<action>`. Each name part
   accepts 1–48 lowercase ASCII letters or digits. Include `description`
   and an object-valued `inputSchema` with type `object`. A changed
   descriptor needs a versioned string migration. Preserve `enabled`.
3. Reconnect for additions. Each invocation rechecks the registration and
   session. An administrator may disable a provider by clearing its
   `enabled` flag. No user-writable executable paths, arguments or aliases
   are accepted. Built-in tool names have precedence. The catalog accepts
   up to 64 registered tools and must fit the MCP frame budget.

Run `python3 tests/ai/mcp_registry.py` against a newly built image to test
discovery, authorization and dispatch in a disposable guest.

## Bundle inventory

CMake generates `mcp-bundles.tsv` in the build directory for the selected
architecture. Each line contains a target name, a source directory relative
to the repository and the installed bundle path, separated by tabs. The
inventory includes system applications and nested Management bundles.

Run `python3 tests/ai/bundle_inventory.py build` after configuring CMake.
Use `--json` for the individual application IDs and tool names, or
`--require-all` to fail when an application has no descriptor. The audit
checks source metadata. Verify central discovery, authorization and actual
execution separately in a guest.

## Local inference

Both `ai mcp` and `ai mcp --desktop` automatically load Qwen2.5 0.5B
Instruct Q8_0 through LibInfer in a private child. To opt out, turn off
**Settings → General → Local model for System MCP**. The preference is
per user. A connection starts the worker only if the model exists,
the policy is available and at least 1,536 MiB of physical memory are
free. The worker checks free memory twice per second and leaves below
384 MiB. It also stops on a desktop session change or within a policy
poll (three seconds plus confd response time) after disabling the model.
The MCP server remains available for non-model tools. Reconnect after
enabling the model or freeing memory. Explicit operator-selected GGUF
paths remain independent of this automatic loading policy.

Only `complete_offline` submits a prompt to the model. Contact data and
desktop responses do not automatically enter the prompt. No external
inference service is involved.

Full image builds fetch the [official Qwen GGUF](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/tree/9217f5db79a29953eb74d5343926648285ec7e67)
(675,710,816 bytes). The build checks the [pinned digest](../sysroot/System/Library/Models/Qwen-NOTICE.txt)
before staging the file. The unmodified model is distributed separately
under [Apache 2.0](../sysroot/System/Library/Models/Qwen-LICENSE.txt).
Offline builds can use `-DANYOS_MCP_MODEL_FILE=/path/to/qwen2.5-0.5b-instruct-q8_0.gguf`.
Use `-DANYOS_MCP_MODEL=OFF` for a smaller image without those weights.
The source repository contains no Qwen weights.

Run the guest test a second time with `--low-memory` on a model-equipped
image. Its 1 GiB guest should handle Contacts requests without spawning
the inference worker.

## Built-in application views

The [built-in catalog](../libs/libconf_schema/src/bundles.tsv) maps each
remaining system bundle to a fixed, read-only view. Run
`python3 tests/ai/bundle_inventory.py build --require-all` after CMake
configuration to check the selected image, including apps with independent
descriptors. This checks coverage and identity, not live tool behavior.

At startup, svc registers one system preference per tool under
`mcp/providers/bundles/<tool>`. Discovery also checks the installed
Info.conf identity. Each invocation starts a private
`ai mcp --bundle <tool>` child with the same parent check as Contacts.
The name comes from the fixed catalog. No shell, path, process identifier,
input value or keyboard command is accepted from a tool caller.

The views report whether the app is running and resource usage for the
signed-in user's matching processes. Each app has its own set of semantic
control roles. If available, the response includes matching window and
control identifiers, enabled flags and numeric selection or progress
states. Protected controls, typed text and titles are excluded. Calculator
also exposes its numeric display. Clock and Calendar read system time,
and system and disk utilities expose relevant system counters. A missing
accessibility channel or a bounded partial scan is reported as partial.
System applications cannot be launched through these views. Only dedicated
providers such as Contacts and anyMail access application data stores.

Run `ai selftest --bundles` in a fresh desktop session to invoke each
installed view through the central server. The test verifies tool identity,
the shape of the response and rejection of an unexpected PID override.
It does not launch every application to populate the views.

For a disposable x86-64 desktop image, run
`python3 tests/ai/live_views.py --image build/anyos-uefi.img`.
This runs `ai selftest --live-views` in an offline snapshot. It opens
Calculator, Notepad, Paint, Clock, Calendar, MouseTest and Minesweeper
one at a time. It compares projected controls with a separate paged
`ui_inspect` query, checks the numeric Calculator result after button
presses and closes the fresh instances. Run this test in a clean session
without pending permission prompts. In the disposable snapshot the host
accepts normal permission prompts after checking the expected app ID.
Screenshot has a legacy compositor
window and currently exposes process counters only.

### Contacts and anyMail integration test

Build `tests/ai/pimtest` separately with the x86-64 anyOS user target and
`-Zbuild-std=core,alloc`. Convert `pimtest.elf` with `anyelf bin` and place
it in `/System/bin/pimtest` **only in a disposable test image**. Run
`python3 tests/ai/live_pim.py --image <test-image>` against a fresh profile.
The host boots an offline snapshot and checks the expected app identity
before accepting each first-run permission dialog.

The client first starts `mailmcpd` directly and requires exit status 1.
Failure to start the executable fails the test. The client then starts
System MCP and verifies that `mail_recent` returns an empty inbox.

The client activates the Contacts app's built-in sample action through
`ui_invoke`, searches the sample address and reads the resulting contact by
ID. It creates a local-only mailbox, checks its folder tree and reads back
four synthetic messages from the cache. The newest is marked deleted.
`mail_recent` must skip it before applying limits of one and three.
Both results must start with the same message (UID 3) and its short
preview. The three-message result also checks unread and flagged states.

The client passes the ID from the one-message result to `mail_show_message`.
The host waits for anyMail to confirm opening the cached original independently
of the provider's acknowledgment. Check the anyMail screenshot for the full
message about the 14:00 meeting in Raum Nord. The preview alone says
“Änderung für heute”.

For the optional anyMail mouse test, add `--folder-drops` on a clean
1024×768 desktop at 100% scale. It drops the second inbox row on empty
space, then on Sent. It drags the next message past the intervening
folders to Trash. After closing both mail windows and Contacts, a new
process checks all six folder indexes and compares each stored message
with its original bytes. The screenshots record each drop.

On the same desktop, use `--delete-selection` instead to test Delete.
Ctrl-clicking the only selected row clears the selection. Delete must
then leave all four messages in place. The test selects rows two through
four and Ctrl-clicks row four again. Only rows two and three should move
to Trash. The same readback checks the four originals in their folders.

Use `--unified` on a fresh desktop to create two local accounts with
the same UID and Message-ID. Check that Copy 1 precedes Copy 0 despite
the different time zones. Star Copy 1, use J to reach Copy 0 and check
the warning after Delete. Inspect the two reply captures for the east
and west sender accounts, matching recipients and quoted bodies. No
message is sent. A separate process checks both inboxes for unchanged
original bytes and flags after the windows close.
