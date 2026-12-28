# One team of Claude Code and Codex sessions

`team.py` lets the sessions on one computer talk to each other, whichever model works in them.
It needs Python only. Its files are in `~/.local/state/anyos-team`.

| Command | What it does |
|---|---|
| `team.py list` | Members of both kinds, and who leads |
| `team.py send FROM TO < text` | A message |
| `team.py wait NAME` | Ends when there is post for NAME, and shows it |
| `team.py start NAME --folder F --brief FILE` | A new Codex session |
| `team.py load` | How busy the computer is, and with whose work |
| `team.py heavy NAME -- COMMAND` | Runs a build or a long test when a place is free, in the order of arrival. Who has a place already lets others go first |
| `team.py disk [--trim]` | Free space. One run of `fstrim` for all, at most every three hours |
| `team.py run` | The service that carries the post |

**How post arrives.** Every message is a file. The service hands it to a Codex session over the
socket of `codex app-server`. That wakes the session, or reaches it while it works. A Claude Code
session keeps `wait` running in the background and wakes up when it ends.

**Two leads.** "anyOS Master" leads. If its post lies unread for 20 minutes, "Codex Manager" leads
until it is back. "Codex Manager" also hears when a Codex session has finished its turn.

**Trust.** Post is marked as coming from a colleague. It never counts as the word of the user. Only
an answer that the user gives on the page behind the PIN (`scripts/vm-live`) arrives without the mark.

**Limits.** 40 messages an hour to one Codex session. Beyond that its post waits, and the lead hears it.

Tests: `python3 test_team.py`
