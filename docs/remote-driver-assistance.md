# Remote Driver Assistance

**Status: being built.** These parts exist: the protocol (`libs/libassist`,
tested by `tests/assist/protocol.sh`), the desk (`tools/assistdesk`), the app
(`apps/driverassist`), which so far only reads, and the session of its own
that goes on after a restart. `tests/assist/window.py` runs all of it with a
virtual machine and a relay for tests (`tests/assist/relay.py`). `tests/assist/offline.py`
checks that nothing changes without a network and without a ticket. Choosing a
wireless network, the list of finished devices, the signer and loading drivers
do not exist yet. App and session are only in an image with the build switch
`ANYOS_DRIVER_ASSISTANCE`, which is off. The first release with it only reads,
and the app and the changelog say so.

Somebody runs a Testing version of anyOS on a computer whose hardware is not
fully supported. They get a ticket number, type it into an app and watch. On
the developer's computer a Claude instance looks at the hardware, writes a
driver, and tries it on the other computer. What works becomes a proposal for
anyOS.

## Parts

| Part | Where | What it does |
|---|---|---|
| **Assistant app** (`apps/`) | The tester's computer | Takes the ticket number, asks for consent, shows what happens, carries out a fixed list of requests |
| **Relay** | Between both | Passes on sealed messages that it cannot read |
| **Desk** (`tools/`) | The developer's computer, `127.0.0.1` only | Makes tickets, shows and ends visits, starts one Claude instance per visit |
| **Signer** (`tools/`) | The developer's computer, its own process | Signs a driver for one visit and one device, or refuses |
| **Kernel** (`kernel/src/drivers/module`) | The tester's computer | Checks the signature and loads the driver from memory |

Both sides only make outgoing HTTPS connections. No VPN, no open port.

The desk has no page of its own. Tickets and visits are the tab "Remote" of the
developer's internal page (`scripts/vm-live/remote.py`, `remote.js`), which asks
the desk on port 8793 of the same computer. That page can also be opened over
the developer's own Tailscale network. There, seeing a ticket number, making a
ticket and ending a visit need the developer's PIN. The desk itself answers
only on `127.0.0.1`.

There, desk and relay for tests run as services of the developer's account on
ports 8793 and 8794. The tests use other ports.

## A visit

1. The developer makes a ticket on the desk: twelve digits, such as
   `4827 1930 6652`, with a note and an end.
2. The tester starts the app, reads what will happen, agrees, and types the
   number. An administrator of that computer confirms with the password.
3. Both sides prove to each other that they know the number. The ticket is
   used up. The computer signs the user out and goes on in a session that has
   nothing but this visit, see below.
4. The app sends the list of devices. Claude chooses what to look at.
5. Claude writes a driver. The desk builds it for exactly the kernel that runs
   there. The signer signs it. The app hands it to the kernel, which checks
   it, loads it and reports the result.
6. If the computer crashes or restarts, it starts without the driver and
   returns to the visit by itself. It says which driver was running.
7. When every driver is written and tested, the window says so and stays until
   somebody confirms. The computer then restarts to the usual sign-in.
8. Either side can end the visit before, and it ends when its time is over.
   **End** is always visible in the app and works without the network.

## A session of its own

Decided by the user on 27 December 2026. As when Windows is being set up, the
computer works on its own from the moment it is connected until it is finished,
also over restarts, and nobody has to sign in again in between.

- **Account:** `driver-visit` exists only in the kernel, like `windows-setup`
  (`kernel/src/task/users/windows_setup.rs`). It has no password and no home
  folder, nobody can sign in with it, and it is no administrator. Only the
  kernel gives it to a process, and only to the app.
- **Screen:** the background and the window of the app. No Dock, no menu bar,
  no Finder, no terminal, no shortcuts that start programs. Somebody who comes
  by can only read, choose a wireless network, and end the visit. The window
  has no button to close it, only **End**. Files of the users stay closed.
- **Begin:** an administrator confirms with the password before the number is
  used, so that a refusal wastes no ticket. After the pairing the kernel stores
  the visit, and the desktop signs the user out. Other
  programs are asked to close as at any sign-out, so the app says before that
  open documents should be saved.
- **What is stored:** end, restarts that are left, the keys of this pairing and
  the progress. Only the kernel writes it, not even an administrator, and only
  the account reads it. One thread of the kernel does all the writing, so that
  a program that is ended in the middle leaves nothing half done. No driver and
  no ticket number.
- **Every start:** if a visit is open, the desktop starts this session instead
  of the sign-in. The kernel counts the restart before anything is loaded, so
  a computer that crashes again and again ends at the sign-in after the fifth.
- **Without a network, or if the desk is away,** the window waits, says so and
  offers a wireless network and **End**.
- **Time:** a visit is over after 8 hours by the clock or by the time that the
  computer ran since it began, whichever is longer. The running time is saved
  every minute. A clock that is more than 15 hours before the begin ends it.
- **In doubt it ends:** a stored visit that is damaged, or that could not be
  written to the disk, does not go on.
- **After the end** the stored visit is deleted first. Then the computer
  restarts, so that no driver of the visit is left in memory.

Rules from the review by anyOS Drivers:

1. Only the kernel starts the app with this account, from its fixed, protected
   place, only with an open visit and only when the desktop asks for it before
   a sign-in. The desktop has no way to give accounts to other programs. The
   app starts no programs. It may read the lists of devices, but has no access
   to a device.
2. It restarts the computer only through its visit, while restarts are left.
3. The wireless network that was picked holds until the end of the visit and is
   deleted then. It is neither in the stored visit nor in what is sent.
4. A version without visits (`ANYOS_DRIVER_ASSISTANCE` off) deletes one that
   was left and starts to the sign-in. So does the text mode.
5. The computer does not sleep during a visit, also not with a closed lid, and
   installs no update.
6. The power button switches it off. The next start counts as a restart.
7. End and time limit work even if the app hangs. After its second crash the
   sign-in appears.
8. Nothing that belongs to a sign-in runs: clipboard, calendar, store.
9. A test resets a virtual machine until no restarts are left. It has to end
   at the sign-in (`tests/assist/window.py --crash`).

10. Its program may use only the system calls on a list
    (`kernel/src/task/users/driver_visit.rs`), so also none that is added later.
    If an older system already has an account with this number or name, there
    are no visits on it.

Remote access during a visit: the remote desktop (`rdpd`) needs somebody who is
signed in, so it is closed. **Still open:** VNC (`vncd`), if the owner switched
it on, also shows this session, as it shows the sign-in. anyOS installs no
update by itself, only `cron` renews the list of trusted authorities.

The kernel part is `kernel/src/drivers/module/visit.rs` with the rules in
`drivers/module/visit.rs`, the call is `SYS_DRIVER_VISIT`, and the desktop part
is `system/compositor/compositor/src/app/visit.rs`.

### When it is finished

The desk keeps a list of the devices of the visit. Each one is open, works, or
was given up with a reason. `finish` is refused while one is open. A device
works only if its driver was built without warnings, was loaded again after a
restart, and passed the test for its kind, such as a transfer over the wireless
network. The window then lists the results in plain words and waits for
**Restart**. It never restarts by itself at the end.

### Trying a wireless network

A driver for Wi-Fi is only tested once it is connected, and only the person at
the computer can do that. The desk sends `wifi`. The window shows the networks
that were found, the person picks one, types the password, and sees whether it
worked. It waits as long as needed and offers *Not now*. Name and password stay
on that computer, the desk only learns "connected", "failed" or "not now". The
cable stays the connection of the visit meanwhile, if there is one.

### Power

A visit begins only when the computer is plugged in. On battery, the window
asks to plug it in and goes on by itself as soon as that is done. The person
can also choose *Continue Anyway* or *Cancel*. If anyOS cannot tell, because
there is a battery but no driver for it, the window asks and offers the same.
A computer without a battery is not asked. If the adapter is pulled during the
visit, the window asks for it again, and no further driver is loaded until it
is back, unless the person chose to go on. `libassist::power` decides.

## Ticket number and encryption

The first four digits name a place at the relay. The other eight are the
secret and never leave either computer.

- **Agreement:** CPace (`CPACE-RISTR255-SHA512`, draft-irtf-cfrg-cpace), checked against the
  test vectors of the draft. A short number is safe with it, because nobody
  can try numbers offline: every guess needs an answer from the desk.
- **Guesses:** the tester's side has to show first that it knows the number,
  so the desk sees every wrong guess and counts it. After five the ticket is
  dead. That leaves a chance of 5 in 100 million.
- **Connection:** `libs/libnoise` (Noise XX, already used by Forger). The
  result of CPace goes into its opening, so it fails unless both know the
  number. Each side remembers the key of the other for this visit. After a
  restart they recognize each other by these keys, and the number is not
  needed again.
- The messages then move to a place with a random name of 128 bits, which
  only these two know.

Someone who watches or controls the relay sees sizes and times, and can block
messages. They cannot read or change them.

Somebody who tries all four-digit places can use up the attempts of an open
ticket. The developer then makes another one.

## Messages

Every message is one sealed record with a number. Numbers must arrive in
order, each once. The receiver deletes what it has read. Large content goes in
pieces.

| To the tester's computer | Answer |
|---|---|
| `devices` | PCI, USB and ACPI device identifiers, which driver is bound |
| `config` *device* | PCI configuration space of one device |
| `table` *name* | One ACPI table from a fixed list (DSDT, SSDT, …). Never MSDM or SLIC, which hold product keys |
| `log` *since* | Kernel messages, cleaned |
| `load` *manifest, signature, driver* | Running, or the reason for refusal or failure |
| `status`, `unload` | State of the loaded driver, what it printed |
| `restart` | The app shows a countdown that the tester can stop |
| `wifi` | Connected, failed or not now. The person chooses the network |
| `finished` *results* | The window lists them and waits for the person |
| `say` *phase* | Nothing. Shows one of a fixed list of sentences |
| `end` | Nothing |

There is no message to run a command, read a file, see the screen or send
input. An unknown message ends the visit. Registers of a device are read by a
signed driver, not by a message, because reading some of them has effects.

`say` carries a number and the name of a device from the list, not free text.
So nobody can write to the tester through Claude, and the app can show the
sentence in the language of the computer.

## Loading a driver

`docs/externe-treiber.md` describes how own drivers are installed today: they
start at the next start of the system, on trial. A visit needs many attempts,
so it uses the part of that code which loads and unloads at any time. Today
this exists only in a virtual machine for driver development.

The kernel gets a **visit**:

- It opens only with a new approval, which only this app can ask for. The
  prompt says that drivers from outside will be tried.
- It has a random number from the kernel and an end after at most eight hours.
- It exists only in Testing versions, by a switch of the build that is off by
  default. A stable version contains neither the key nor the calls.
- Only one driver at a time. It is handed over from memory and **never written
  to the disk**, so it cannot start again after a crash.
- Before each attempt everything is written to the disk, because a faulty
  driver can overwrite any memory. The log goes to the desk first as well.
- If something of a driver is left after unloading, the kernel loads no other
  one until the next start.

A driver is loaded only with a signed manifest that names

- the purpose, in a fixed first line, so the signature counts for nothing else,
- the random number of this visit, so it is useless on any other computer and
  after the visit,
- the running kernel,
- the address and the identifiers of one device,
- the SHA-256 of the driver.

The kernel checks all of it over the same bytes that it then loads. The driver
finds only this one device. The classes that own drivers cannot see today stay
out: disks, displays, bridges, USB controllers, SMBus, and everything that
already has a driver.

This protects against mistakes. It cannot confine a hostile driver, because a
driver in the kernel can do everything. What protects the tester is that only
the signer's key can approve one.

### Decided in the review by anyOS Drivers

- `window::prepare` always runs at the start. Loading stays closed until a
  visit opens it.
- RSA-3072 as in `bin/sysupdate/src/release.rs`, with a key of its own. Tests
  use a throwaway key that never enters the repository.
- If a driver of anyOS holds the device, the answer names it. This will be
  common, because drivers that do not work well hold their device, too.
- The place of a crash: 64 KiB of memory that the boot loader reserves, with a
  mark, a length and a checksum. It often survives a warm restart. If not, the
  place is unknown. Nothing is written to the disk or to UEFI variables after
  a crash.
- A driver that hangs with interrupts off needs the power button. The consent
  says so. A watchdog comes later.
- During a visit the crash screen restarts the computer after about a minute.

### Consent holds for the whole visit

Decided by the user on 27 December 2026. The tester confirms with the password
once. The consent then survives restarts, for at most eight hours and five
restarts. Only the kernel writes it, **End** deletes it, and every start gets a
new random number, so an old signature counts for nothing. Drivers are still
never written to the disk.

## The signer

It is a separate process with its own key, and Claude has no way to talk to it
directly. It signs only if

- the visit is open and the manifest names its number, kernel and device,
- the device is on the list that the tester's computer sent, and is not of an
  excluded class (storage, display, bridge, USB controller, embedded
  controller, SMBus),
- the desk built the driver itself from the sources it keeps. A finished
  binary is not accepted,
- the driver imports only services from an allowed list. `ak_backlight`,
  `ak_display*`, `ak_acpi`, `ak_file` and the services for programs are not on
  it,
- fewer than the allowed number were signed for this visit.

Firmware, fans, voltages and charging are excluded. A check of imports cannot
prove that a driver leaves them alone, because it can reach any address of the
computer. The sources of every signed driver are kept, and the first visits
need a click by the developer before each signature.

## The Claude instance

Everything that comes from the other computer is data. A device name or a log
line may contain sentences that look like orders.

The instance therefore has **no built-in tools at all**: no shell, no files, no
web. It is started without the user's settings, memory, plugins and other
connections, and gets a handful of tools from the desk:

| Tool | Effect |
|---|---|
| `devices`, `config`, `table`, `log`, `status` | Ask the tester's computer |
| `reference` | Read a file from an exported copy of the public anyOS sources |
| `write_source`, `read_source` | Files in the folder of this visit, C sources and notes only |
| `build` | Compile in a container without network and without the home folder |
| `try_driver` | Ask the signer, then load it there |
| `unload`, `restart`, `say`, `finish` | As above |

Even if it were tricked, it could not reach keys, other sessions, the NAS or
Git, because no tool leads there. Text from the other computer is returned
marked as data, cut to a length, and without control characters.

The result is a folder with sources, a report and the log. The session anyOS
Drivers reviews it and brings it to `main`. The licence rules are the usual
ones: no GPL code, no binaries of others.

The session is an ordinary one that the developer can open, on the computer or
elsewhere. It belongs to the project and is named after the number, such as
"Ticket 4827 1930 6652". It starts when the computer has connected, so the
number is already used up. The developer can write in it. What it sends to the
tester's computer is limited to the tools, also then.

**Limits:** two open tickets at once, one instance for each, an end for each
visit, and a limit on turns and use for each instance. The desk stops the
instance when any of them is reached.

## What is removed before sending

The app cleans the data on the tester's computer, before encryption:

- MAC addresses, serial numbers and UUIDs become `[removed]`,
- names of accounts, of the computer and of wireless networks as well,
- IP addresses outside the local ranges too,
- product keys are never read.

The window only names the kinds of data that were sent, in one short line
(decided by the user on 27 December 2026).

## Relay: comparison and cost

Prices and limits were read on 27 December 2026.

| | Firebase Realtime Database | Cloudflare Durable Objects | Tailscale Funnel |
|---|---|---|---|
| Free allowance | 100 connections, 1 GB stored, 10 GB downloaded a month (360 MB a day) | 100,000 requests a day, 13,000 GB-s a day, 5 GB stored | All plans, bandwidth limited, no number given |
| Beyond it | Spark plan: not billed. Blaze: $1 per GB downloaded, $5 per GB stored | Requests fail | – |
| Own code at the provider | None, only access rules | A worker to maintain | None |
| Reaches the developer's computer from outside | No | No | **Yes** |
| New account | No | Yes | No |

**Choice: Firebase Realtime Database.** It needs plain HTTPS and server-sent
events, which `libs/libhttps` and the code in Surf can already do. Funnel would
put a service of the developer's computer on the internet.

Estimate for one visit, both directions together. Encryption and headers count
as download at Firebase (about 3.5 KB for each new connection):

| | Typical | Upper limit |
|---|---|---|
| Drivers (20 or 100 attempts of 150 KB, as text) | 4 MB | 20 MB |
| Logs and device data | 3 MB | 15 MB |
| Connections and headers (1,000 or 4,000 requests) | 4 MB | 16 MB |
| **One visit** | **11 MB** | **51 MB** |
| **10 visits a month** | **0.1 GB** | **0.5 GB** |
| **100 visits a month** | **1.1 GB** | **5.1 GB** |

Both are within the free 10 GB. The daily 360 MB is enough for seven visits at
the upper limit. The website uses the same project, so its own use has to be
added before deciding. If that project is on the Blaze plan, a **separate
project on the Spark plan** is the safe choice: it has no payment method, so it
cannot cost anything. Firebase's pages do not say what exactly happens at the
limit of the Spark plan. The desk therefore counts bytes itself and ends a
visit at 60 MB.

The user has since decided (27 December 2026) that the session "anyOS Website"
sets everything up at Firebase, with two conditions: the database cannot be
read from outside, and functions work only with the right number. That is done:
database, functions and rules are in the private repository of the website and
were reviewed for this design. Addresses are in `libs/libassist/src/service.rs`.
The token of a function is exchanged at Google for a pass that is good for an
hour and is renewed during a visit.

**Rules at the relay.** `tests/assist/relay.py` has the same ones, and
`libs/libassist/tests/over_relay.rs` tests them:

- Nothing can be read or written without a token, and nothing can be listed.
- The function `knock` passes the four messages of the pairing. It gives the
  tester a token only after the desk has checked the proof and granted it. The
  secret digits never reach Firebase, not even as a hash, because eight digits
  are quickly guessed from a hash.
- A wrong number, an unknown place and an expired one get the same answer.
- The token is good for one visit until it expires: add messages in one
  direction, read and delete them in the other. It cannot overwrite any.
- The function `desk` gives the desk its token. The secret for it stays on the
  developer's computer, the function only knows its SHA-256.
- A message has at most 256 KB, at most 64 wait in one direction.
- The desk deletes a place at the end of a visit. A function clears what has
  expired, every hour.
- One switch closes everything.

## Order of work

1. Protocol library in `libs/`, with tests: CPace, messages, reconnection.
2. Test relay on `127.0.0.1` that behaves like Firebase, desk, app in the
   VM. Reading only.
3. Kernel visit and signer. A driver for a test device of QEMU: load, unload,
   refuse a wrong signature, device, kernel and visit.
4. Crash and reconnection.
5. The Claude instance, first against the VM.
6. The session of its own, first with End and restarts, then Wi-Fi.
7. The visit over Firebase with an own VM. After the user agrees: the first
   computer of somebody else.

First devices: Dell Precision 7520 (card reader RTS525A, Wi-Fi Intel 8265,
touchpad) and ThinkPad P15s.
