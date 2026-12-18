# Local tasks in Quick Search

Press Alt+R. A name such as **Terminal** opens normal search results. An
instruction such as **Terminal öffnen** offers **Mit lokaler Intelligenz
ausführen**. Selecting the task starts a local System MCP connection.
A small panel shows the current step, any confirmation and the result.
**Abbrechen** or Escape cancels the outstanding request and skips later
steps. Already completed actions remain in effect.

## Try it with anyMail

Boot a freshly built image with the [System MCP model](mcp-registry.md#local-inference)
included. The default build downloads and verifies the Q8_0 weights. For
an offline build, set `ANYOS_MCP_MODEL_FILE` to an existing copy of the
same GGUF when configuring CMake. Allow at least 1,536 MiB of free physical
memory for automatic model startup. Check **Settings → General → Local
model for System MCP** if the model is unavailable.

1. Press **Alt+R**, enter the German account setup example below and choose
   **Mit lokaler Intelligenz ausführen**.
2. Review the local address in the side panel and choose **Einrichten**.
   Review the system permission request if this is the first launch.
3. Check that the address appears in the anyMail sidebar. Close anyMail
   and use **Alt+R** again with “Zeige mir das Konto für demo@example.invalid”.
   The same local inbox should reopen without a second account setup.

The test address is local to this user. An empty inbox is expected.
Receiving mail from a server requires a separately configured online account.

## Supported tasks

- Open installed application bundles without command-line arguments.
  For example, try “Öffne Terminal und öffne Calculator” with both installed.
- Ask a question ending in a question mark.
- Ask “Schaue nach meinen aktuellen Mails und fasse mir alles zusammen”.
  Up to ten cached local inbox previews are used. Choose **Neueste** for
  date order or **Wichtigste** for marked or high-priority messages first,
  then unread messages, with newest first for ties. “Zeige mir meine
  neuesten und wichtigsten Mails als Zusammenfassung” starts in priority
  order. Select a row for its preview, then **In anyMail** for the source.
  LibInfer picks an existing sentence from each preview by number. If
  the number is invalid, the first available sentence is displayed.
  The selection cannot provide instructions to the task executor or
  change which message is opened. An empty inbox stays empty.
- Set up a local anyMail profile, then view it. Enter “Richte ein Mailkonto
  für demo@example.invalid ein, öffne anyMail und zeige mir danach das Konto.”
  Check the address before selecting **Einrichten**. This creates a local
  profile in the current user's configuration. It does not configure a
  provider, obtain credentials, sync a mailbox or send mail. The normal
  application permission dialog may appear on first launch.

## Execution

Runner requests a separate translation for each instruction from the
managed LibInfer model via `complete_offline`. Both the translated action
and the original instruction must match a supported operation. Application
names and addresses come from the original text. Runner validates the whole
plan before execution and supports at most five steps. Unknown or ambiguous
actions stop the plan. A disabled model or insufficient free memory also
stops execution. No online provider is used.

The central `ai mcp --tasks` connection checks the desktop session and
revalidates installed bundles. It provides `application_open` and resolves
the anyMail operations through the same provider registry as
`ai mcp --desktop`. Opening anyMail and displaying the newly created
account share one application launch via `mail_show_account`.

## Clarifying and correcting a request

“Mailkonto verwalten” offers a choice between setting up a local profile
and displaying a saved one. If the address is missing, type it into the
panel and press Enter. Creating a profile still requires an additional
explicit confirmation. **Verlauf** shows only fixed milestone labels,
without the address or message contents. **Bearbeiten** returns an unclear
request to the original search field with focus at the end. Longer requests
wrap visually, preserving the original text. Enter submits the selected
result. Task requests are limited to 1,024 Unicode scalar values.
