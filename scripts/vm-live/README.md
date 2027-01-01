# Live test desktops

Start the read-only dashboard before launching the guests from the same
checkout and user account. A linked Git worktree without a local dashboard
can publish to the primary checkout by setting a valid
`ANYOS_VM_PREVIEW_LABEL` such as `WXE/Blender` on the test process.
The dashboard also accepts `WXE · Blender` with spaces around the middle dot.
A slash always takes precedence as the group separator.
Unnamed previews stay local to their checkout.

```sh
python3 scripts/vm-live/server.py
```

Open [the local dashboard](http://127.0.0.1:8792/). For a local network,
set `--bind` to the private interface address and `--allow` to its subnet.
Everyone on the allowed subnet can see published screenshots. The viewer
has no login. Set `ANYOS_VM_PREVIEW=0` for tests with private screen content
and for performance runs that must avoid capture overhead.

The overview refreshes every 500 ms. Open a desktop to request up to
15 frames per second for that machine. On Linux hosts with Pillow, FFmpeg
and NVIDIA NVENC, the publisher starts one H.264 encoder shared across
viewers of that guest. The browser uses Media Source Extensions to play
400 ms fragmented MP4 segments. The short rolling playlist lives in the
private runtime directory. The web service never launches an encoder or
opens a monitor connection.

Set `ANYOS_VM_VIDEO=0` on a launcher to disable video encoding. When the
encoder is unavailable, Pillow can publish JPEG snapshots at up to 8 Hz
in the detail view. Without Pillow the publisher uses PNG snapshots.
Capture skips busy monitor cycles and backs off on slow hosts. Actual
rates depend on the guest, network and decoder. Use `ANYOS_VM_PREVIEW=0`
for measurements that require zero capture work.

Hidden tabs stop polling. A focus request expires after 1.5 seconds and
capture pauses six seconds after the last visible viewer stops polling.
An unchanged snapshot is republished every two seconds. Reload open tabs
and start new test guests to pick up browser and publisher changes.

The compatibility harness starts publishing at login. Standalone QEMU
launchers can publish without changing their existing monitor or input
automation. Import `vm_preview` from `tests/compat`, pass the final argument
list before spawning QEMU and point the callback at the test log under
`build/<group>/<run>/`.

```python
attach = vm_preview.standalone_monitor(command)
process = subprocess.Popen(command)
attach(process, serial_log)
```

Only the test process connects to the additional private monitor. The
web service reads status files and images. Screenshots are taken while a
viewer polls the dashboard. Normal exit removes the preview immediately.
After an interrupted publisher the dashboard marks the guest stopped after
six seconds and removes stale files after two minutes on its next refresh.

## Test logs on a RAM disk

By default, previews require a log inside this checkout's build directory.
For a public test desktop with logs elsewhere, set a label on that test
process only. Both the compatibility harness and standalone monitor use it.

```sh
ANYOS_VM_PREVIEW_LABEL='AXE/Orbit' python3 tests/compat/axe_guest.py
```

The label consists of a group and a run name separated by one slash.
Spaces immediately around the slash are ignored (`Group / Test` and `Group/Test` are equivalent). Each
part starts with an ASCII letter or digit and allows letters, digits,
spaces, periods, underscores and hyphens up to 48 characters. Invalid
labels suppress publication. `ANYOS_VM_PREVIEW=0` always takes precedence.
Never export a label across unrelated tests. A running agent appears only
while it has a published guest. Compiles and offline tests have no desktop.

## Sessions without a virtual machine

With `--chat`, a session that runs no virtual machine has a card with the last
picture of its desktop, or a newer picture that it looked at (`resting.py`). No
virtual machine is asked for it. Pictures older than a minute are not shown.

## What the agents say

The second tab shows what the Claude Code sessions of this checkout and of its
worktrees say, in one chat, with the pictures they look at. Choose an agent to
see only that one. Tap a picture to enlarge it.

```sh
python3 scripts/vm-live/server.py --port 18792 --proxy-authority host.example.ts.net:8446 \
    --chat --private ~/.config/anyos-test/wifi.conf
```

`chat.py` reads the end of the transcripts below `~/.claude/projects` and
`~/Development/claude-zwei/projects` for the same checkout and worktrees. It
follows them. It never writes to them, and nobody can talk to a session through
the page. Commands, their output and the messages of the user are left out.
Known forms of keys and the values of the files named with `--private` are
replaced. Pictures cannot be checked like that, and an agent can mention
anything, so treat the chat as confidential: `--chat` works only on a loopback
listener behind a proxy that knows its visitors, such as Tailscale Serve. A
listener for the local network has no sign-in. Give it the address of the
other one with `--chat-link`, then its second tab leads there.

The ring shows the average weekly usage of all accounts, with an arc in the
color of each. Tap it for every account, reset times, other limits and assignments. The weekly comparison uses Claude and Codex. A third Claude account in `~/Development/claude-drei` appears as soon as it is signed in. Claude 2 has
its own arc, a numbered star and a separate group for entries with
`"team": "claude2"` in `balance.json`. Its transcript IDs are separate.
If two transcripts have the same terminal ID, answer in Claude directly.

While somebody views the chat, `usage.py` checks the local Codex service
and runs `claude -p /usage` every five minutes. A separate command sets
`CLAUDE_CONFIG_DIR` to `~/Development/claude-zwei`. Its arc stays hidden
when that directory or sign-in is missing. Only the CLI handles sign-in.

On phones and tablets the sun button keeps the screen on. It is off until
somebody taps it, works only over HTTPS, and ends when the page is hidden.

## Answering questions of the agents

A session that ends its turn with a question appears above the chat, with *Yes*,
*No* and room for another answer. The question has to be the last paragraph of
the message and end with a question mark. It stays until the owner answers it
here or in the session, or removes it with the cross.

    --answers ~/.config/anyos-sessions/answers.json \
    --terminals ~/.config/anyos-sessions/sessions.tsv

The answer is typed into the tmux session of that agent, together with the
question it belongs to. Nothing is typed if the session shows a dialog, for
example for a permission, or if somebody has begun to write there.

The agents run on the same computer and must not approve their own requests.
Answers therefore need a PIN that the owner chooses at the first answer. Only a
salted hash is kept, five wrong attempts lock it for 15 minutes, and a browser
stays signed in for 30 days. Requests must come through Tailscale Serve, from
the page itself, and from the visitor who chose the PIN. This keeps an agent
from answering by calling the server. It is no wall against a program that runs
as the same user and wants to cheat, because such a program can reach tmux too.
Delete the file to choose a new PIN.

A visitor with another Tailscale account than the owner of the PIN is a guest: the page shows the same
machines and messages without open questions and without any button that orders something, and the server refuses every
POST. Sharing the machine in Tailscale shares all its ports, so limit guests to port 8446 in the access rules.

## Ordering a release

*New release* on the agents tab orders a Testing or a Stable release of anyOS
with the time it should be ready. For a Stable one the page suggests the focus
that follows in the cycle, from the table in `docs/releases.md` on `main`.

    --releases claude-anyos

The order is typed into that tmux session like an answer, and needs the PIN.
That session plans the work and tells the others. The order stays visible until
it is withdrawn or done. After the release is public, the session runs:

```sh
python3 scripts/vm-live/releases.py ~/.config/anyos-sessions/releases.json done testing
```

## Remote driver assistance

The third tab shows the tickets and visits of the desk of
Remote Driver Assistance, makes
tickets, ends visits, and leads to the conversation of a visit.

    --desk 8793

While the desk uses the relay for tests, `--desk-local` says so on the page.

The desk itself listens only on this computer and has no sign-in. The page asks
it on behalf of the owner: numbers of tickets are only shown, and tickets only
made or ended, after the PIN.

If the anyOS on the other computer can load drivers, the card of the visit has
"Allow drivers". It names the devices and what can happen, also needs the PIN,
and can be taken back. Without it the desk refuses every driver.

## Hardware Lab

The fourth tab shows the rented test computers (`docs/hardware-lab.md`): what
they cost this month and at most, when they end, and every run with its results
and pictures. "End now" ends a computer and needs the PIN. Nothing can be
ordered here.

    --lab scripts/lab

The page asks `lab.py state` in that folder, so a fault of the lab does not stop
the page. `guide.md` in the state folder of the lab is shown as "What you have to do". Closing it hides
this text on all devices (`guide.seen`); another text shows up again. Warnings cannot be closed.

## Private HTTPS with Tailscale Serve

Run a second listener under the same OS user as the preview producers.
Replace the example hostname with the machine's full tailnet DNS name.
Choose an unused HTTPS port. The HTTPS origin must match the proxy
authority exactly.

```sh
python3 scripts/vm-live/server.py --port 18792 --proxy-authority host.example.ts.net:8446
```

In a second shell, configure [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve).

```sh
tailscale serve --bg --https=8446 http://127.0.0.1:18792
tailscale serve status
```

Open the reported HTTPS URL from a permitted tailnet device. Everyone with
access to this endpoint can view published desktops. Restrict access using
tailnet policy. Keep the listener on loopback and avoid public forwarding.
To stop just this endpoint, run `tailscale serve --https=8446 off`.

## Messages to the managers

The round button writes to the session that leads the agents (`--releases`), typed or spoken. If its terminal takes no
text, or the second manager leads at the moment, that one gets the message through the post of `scripts/team`. Like every
answer it needs the PIN. *Speak* uses the dictation of the browser, which may send the sound to the maker of the browser
(Apple or Google). Only the text reaches this server, after *Send*. An unsent text stays in the browser.

## Reports of the managers

The button above the pen offers three orders with one tap: the current status, a view of the
stability, and waking the agents. Each needs the PIN and goes to the leading manager as a fixed
text from `tasks.py`. The manager files the answer, and the page shows it under the button:

    python3 scripts/vm-live/tasks.py status < report.json

The fields are described at the top of `tasks.py`. An order without a report can be repeated
after 15 minutes. Reports stay in `~/.local/state/anyos-team/reports`, not in the repository.
