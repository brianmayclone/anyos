# Remote Driver Assistance

**Status: being built.** These parts exist: the protocol (`libs/libassist`,
tested by `tests/assist/protocol.sh`), the desk (`tools/assistdesk`), the app
(`apps/driverassist`), the signer (`tools/assistsign`), and the session of its
own that goes on after a restart. `tests/assist/window.py` runs all of it with a
virtual machine and a relay for tests (`tests/assist/relay.py`). `tests/assist/offline.py`
checks that nothing changes without a network and without a ticket. App and
session are only in an image with the build switch `ANYOS_DRIVER_ASSISTANCE`.
The versions up to 0.5.7339 only read, and the app says so there.

Loading drivers has a build switch of its own, `ANYOS_VISIT_DRIVERS`, which is
off by default. Without it the kernel has neither the key nor the calls. The
user has decided that the next Testing version has it. For a stable version
there is no decision yet. The app asks the kernel and shows the matching
consent. `tests/assist/trying.py` tries drivers in a virtual machine, with the
signer (`tools/assistsign`).

`ANYOS_PS2_SYNAPTICS` is another switch, also off. The kernel then asks every
PS/2 mouse at the start whether it is a Synaptics touchpad, reads its fingers,
and logs the answers of all others for the visit. It has only been tested with
an emulated touchpad and with the mouse of QEMU.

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
signed in, so it is closed. VNC (`vncd`) ends its connections when a visit
begins and closes new ones at once (`tests/assist/vnc.py`). anyOS installs no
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
**Restart**. It never restarts by itself at the end. The desk sends only which
device it is and whether it works, the app has the words. It sends them again
after an interruption or a restart, until somebody has confirmed. At the moment
the session itself decides what counts as proved.

### Trying a wireless network

A driver for Wi-Fi is only tested once it is connected, and only the person at
the computer can do that. The desk sends `wifi`. The window shows the networks
that were found, the person picks one, types the password, and sees whether it
worked. It waits as long as needed and offers *Not now*. Name and password stay
on that computer, the desk only learns "connected", "failed" or "not now", and
asks for that with a second message, so that nothing else has to wait.

The same page is offered while the visit has no connection, because nobody is
signed in and there is no other place to choose a network. Nothing is saved, so
after a restart the person has to choose it again. A cable is better for a visit.

The desk and the session can only have the page shown. Choosing a network and
connecting needs the person. The kernel lets the program of the visit join and
leave a wireless network only while nobody is signed in, and it cannot switch
adapters. The names of all networks seen since the start are removed from
everything that is sent, except names of one or two characters, which would take
too much out of the messages.

This works with the wireless drivers of anyOS. A driver that is tried in a visit
cannot offer a wireless network yet. Tests use a made-up radio
(`tests/assist/radio.rs`, build with `ASSIST_TEST_RADIO=1`), because a virtual
machine has none. No real one has been tried this way yet.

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
| `wifi` *ask* | Asks the person, or tells how that stands: not decided, connected, failed or not now |
| `finished` *results* | The window lists them and waits for the person |
| `say` *phase* | Nothing. Shows one of a fixed list of sentences |
| `end` | Nothing |

There is no message to run a command, read a file, see the screen or send
input. An unknown message ends the visit. Registers of a device are read by a
signed driver, not by a message, because reading some of them has effects.

`say` carries a number and the name of a device from the list, not free text.
So nobody can write to the tester through Claude, and the app can show the
sentence in the language of the computer.

### Asking for more

The session is not limited to the list of devices. During the whole visit it can
ask for the configuration space of a PCI device, for new kernel messages, and
for the ACPI tables `DSDT`, `SSDT`, `FACP`, `APIC`, `MCFG`, `DMAR` and `IVRS`.
They name the devices on I2C and how they are wired. Other tables can hold the
product key or the serial number, so neither the protocol nor the kernel knows
them. Registers of a device are read by a small driver that prints them.

### Publishing the results

Every run on real hardware goes into [hardware-tests.json](hardware-tests.json),
also failures. For a visit on somebody else's computer that needs their agreement:
the page before the number says that the model and the results are published.
Versions without that sentence do not count as agreement, so a visit from one
of them gets no entry. Version 0.5.7385 and all before it are without.

An entry has the model, the version of anyOS, the devices and the results. It
never has a name, a serial number, an address, the number of the ticket or
lines of the log. The app does not send the model. It comes from the person or
from the developer. If nobody names it, the entry has a general description that
the person gives, such as "notebook, Intel 10th generation", or there is none.

`owner` is `volunteer`. `way` is `direct` for what the visit itself has shown,
and `report` for what somebody only told. A device without a driver has an empty
`driver` and the result `no driver`. `python3 tests/compat/hardware_tests.py
--write` checks the list and makes the page.

### Testing graphics

A driver for graphics is far too large to be written in a visit, and it has to
start before the desktop. But some versions of anyOS contain a complete one for
Intel (`i915.mod`). `test_graphics` restarts the computer
and starts that driver once, just as its entry in the start menu does. The
developer must have allowed drivers for the visit.

The kernel notes the test in the file of the visit. The note holds for one start
and is used up before the driver runs. If the computer stops or stays black, the
person switches it off and on, and the next start is without the driver. The
kernel then says that the last start did not reach the developer. A display with
the picture of the firmware goes on working like that. There is
nothing like it for NVIDIA. `amdgpu.mod` is not offered: the kernel looks at the
video part of AMD cards before it reads the visit, and nobody has tested whether
that disturbs the driver. The entry in the start menu prevents it.

## Loading a driver

`docs/externe-treiber.md` describes how own drivers are installed today: they
start at the next start of the system, on trial. A visit needs many attempts,
so it uses the part of that code which loads and unloads at any time. Today
this exists only in a virtual machine for driver development.

The kernel gets a **visit**:

- It opens only with a new approval, which only this app can ask for. The
  prompt says that drivers from outside will be tried.
- It has a random number from the kernel and an end after at most eight hours.
- Drivers are loaded only with a switch of the build that is off by default.
  A version without it contains neither the key nor the calls.
- Several drivers at a time, one for each device. Each is handed over from memory and **never written
  to the disk**, so it cannot start again after a crash.
- Before each attempt everything is written to the disk, because a faulty
  driver can overwrite any memory. The log goes to the desk first as well.
- If something of a driver is left after unloading, the kernel loads no other
  one until the next start.
- At the end of a visit every driver goes, however the visit ends. The end waits
  for one that is just being loaded or starts, and a driver that was not loaded
  yet is refused. If one does not go, the desktop shows no sign-in, but the
  computer restarts (`tests/assist/trying.py --case starting` and `--case
  stays`).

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
- During a visit the computer restarts by itself ten seconds after a crash.

### Crashes have a limit

A visit goes on after a crash, but not for ever. It ends after five starts in a
row without a connection, and after ten starts in the whole visit that nobody
asked for, whether the computer crashed or lost its power. Restarts by the visit
itself do not count. Afterwards the computer starts as usual.

### Consent holds for the whole visit

Decided by the user on 27 December 2026. The tester confirms with the password
once. The consent then survives restarts, for at most eight hours. It ends
after five restarts in a row without a connection to the developer; every
connection makes them count anew (also decided on 27 December, before it was
five restarts altogether). Only the kernel writes it, **End** deletes it, and every start gets a
new random number, so an old signature counts for nothing. Drivers are still
never written to the disk.

## What there is to do, and where drivers go

The goal of a visit is that every device of that computer works. The desk makes
the list from the devices that the computer sends and from
`docs/driver-compatibility.json` (`tools/assistdesk/src/work.rs`). On it is every
device that is unknown, has no driver, or has a driver that nobody has proved
on a real computer. The session marks each one as working, with what proved it,
or as given up, with the reason. The desk refuses "finished" as long as one is
open, and nothing disappears from the list after a crash or a restart.

Several drivers can be loaded at the same time, one for each device, so that
those that work stay while the next one is written. Every attempt is built and
signed anew with the same key.

**Still open:** a device that a driver of anyOS already holds. The new driver
has to replace that one, so the kernel must leave the device alone from the next
start on, for this visit only. Devices behind a bus (touchpads, USB) and tables
of the firmware need services that visit drivers do not have yet.

### Drivers that work stay on the computer

A driver that was proved during a visit can stay on that computer after it, also
through updates, until anyOS brings its own driver for the device. Only in
versions built with `ANYOS_KEPT_DRIVERS`, which is separate from trying drivers:
the user decided on 28 December 2026 that stable versions may load drivers that
stay, if they are signed for exactly this computer. Trying stays with Testing
versions.

- **The person decides.** The page with the results asks whether the new drivers
  stay. The default is that none does. Without an answer, for example because the
  power was cut, none loads, and the question comes again. If the visit ends in
  any other way, they are gone.
- **An administrator confirms it.** The kernel does not believe the program of the
  visit. It writes the question itself, with the names and devices of the
  drivers, and the desktop shows it as for every other driver
  (`authorization::keep_drivers`). The answer counts once, and only for the
  drivers that the question was about: if one is exchanged meanwhile, it asks again.
- **A second permission.** The one for trying counts for one visit and one
  kernel. The one for staying (`Purpose::Stay` in `drivers/module/permit.rs`)
  names this computer, this device with its identifiers, this file, and the
  version of the services for drivers. The signer builds the driver again and
  signs it only if the same bytes were signed for trying in the same visit. The
  kernel takes it only while exactly this driver runs for this device. The desk
  asks for it (`keep_driver`) only for devices marked with `works`.
- **The number of the computer** is random. The kernel makes it when a driver is
  to stay for the first time, in `/System/var/assist/computer`. A new
  installation gets another one, and older permissions then count for nothing.
- **An interface that lasts.** These drivers use only the services in
  `drivers/module/permit.rs`, whose version is `INTERFACE`. An update must keep
  that version working: the services and what they do stay as they are, or
  `INTERFACE` goes up and kept drivers no longer load. `tests/drivers/permit.rs`
  runs before every push and fails if a declaration in the header, a structure or
  the kernel's side of a service (`interface-1.txt`) differs from the recorded
  one. A test cannot see that a service does something else with the same
  arguments.
- **Files** are in `/System/var/assist/drivers`, and only the kernel writes them.
  Their names have a part of the checksum. A new version is a new file, and the
  old one goes only after the list with the new one is on the disk. A list
  that is there but cannot be read is never replaced: none of its drivers loads,
  and changes are refused.
  Updates never touch `/System/var`. `trying.py --case update` installs a real
  update with another kernel and finds the drivers running after it.
- **Every start checks again**: signature, number of the computer, version of the
  services, checksum, device, kind of device, and the list of withdrawn drivers.
  They load after the drivers of anyOS. If anyOS uses the device itself by now,
  its own driver wins and the kept one stays unused. During another visit none
  loads, so that a better one can be tried.
- **After a crash.** The kernel cannot tell the next start which driver it was,
  or whether the power was cut. So each start is counted on the disk before the
  first of these drivers loads. If that is not possible, none loads. One
  unexpected end is forgiven. The second in a row blocks the driver that was
  added last, the third all. A start counts as proved one minute after somebody
  signed in, or after ten minutes, and sets the count back. A driver that fails
  to start is blocked, too.
- **After that** a message says once per account which device does not work.
  Device Manager shows the driver at its device. There an administrator can try
  a blocked one again, or remove it. `driverctl list`, `retry` and `remove` do
  the same.
- **Start menu:** `anyOS (Without added drivers)` loads neither these nor those
  installed for development.
- **Taking back.** `/System/Drivers/revoked` has a checksum per line, of drivers
  that are never loaded. An update can bring it. If this list is there but cannot
  be read, none loads. The kernel can trust several
  keys, so that a new one can come before the old one goes.
- Drivers for disks stay excluded.

`kernel/src/drivers/module/store.rs` has what drivers of the owner and these
have in common, `stay.rs` the rest, `drivers/module/stay.rs` the rules for
crashes.

Drivers of visits are kept in a separate private repository, `anyos-drivers`.
Its README has the structure. They are not published there and not part of
anyOS.
When a driver may stay, the desk puts its sources with a description into its
checkout (`--drivers`) and commits them there with the state `kept`
(`tools/assistdesk/src/shelf.rs`). It never pushes: the session wrote every line,
so they are read first, also for anything about the tester. A driver that was
judged already is not replaced. **Still open:** a page on which the developer
chooses which of them are tested and taken into anyOS.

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
computer. The sources of every signed driver are kept.

Nothing is tried until the developer has allowed drivers for this visit, once
for all of its devices, because every device needs many attempts (`POST
/api/drivers` with `id` and `allowed`, only from the page). It can be taken back
at any time. The button is in the tab "Remote" of the agents' page and needs the
PIN there. `/api/state` says with `tries` whether the computer can do it.

The private key is only on the developer's computer, encrypted with
`systemd-creds` for this user, like the key for releases
(`~/.config/anyos-assist-sign/visit-driver.cred`). The signer decrypts it into
memory. The public half is `drivers/module/visit.modulus`, inside each kernel
with `ANYOS_VISIT_DRIVERS`. The build checks with `tests/assist/closed.py` that
other kernels hold neither that key nor the code.

If the key is lost, no driver can be tried until there is a new one:

```sh
umask 077; cd ~/.config/anyos-assist-sign
openssl genpkey -quiet -algorithm RSA -pkeyopt rsa_keygen_bits:3072 -out new.pem
openssl rsa -in new.pem -noout -modulus | cut -d= -f2 | xxd -r -p > .../drivers/module/visit.modulus
systemd-creds encrypt --user --name=anyos-visit-driver new.pem visit-driver.cred
shred -u new.pem
```

The new public half counts from the next version of anyOS. Older versions only
take the old key, so their testers have to update first. If somebody else may
have the key, do the same at once and end all visits. A signature alone loads
nothing: it has to name the random number of an open visit, and only the paired
desk can send a driver to that computer.

The signer is `tools/assistsign`. It listens on a Unix socket, takes sources
only, and builds them itself in `bwrap` without a network and without any file
of the user. `tests/drivers/permit.rs` and the kernel use the same list of
services and classes.

## The Claude instance

Everything that comes from the other computer is data. A device name or a log
line may contain sentences that look like orders.

The instance therefore has **no built-in tools at all**: no shell, no files, no
web. It is started without the user's settings, memory, plugins and other
connections, and gets a handful of tools from the desk:

| Tool | Effect |
|---|---|
| `devices`, `config`, `table`, `log`, `status` | Ask the tester's computer |
| `reference` | Read a file of the public anyOS sources, in the version of that computer |
| `write_source`, `read_source` | Files in the folder of this visit, C sources and notes only |
| `try_driver` | Have the signer build and sign it, then load it there |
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

If the desk itself starts again, it has lost the keys of the connection, and the
computer cannot notice that, because the relay still answers. So the desk
remembers the name of the newest connection and puts a piece there that makes no
sense. The app then connects anew.

## For the notes of the Testing version

Text for the first version that tries drivers. Only for versions built with
`ANYOS_VISIT_DRIVERS`.

> **Remote Driver Assistance now tries drivers on your computer.** You get a
> number from the developer. After you have agreed, drivers for devices that do
> not work yet are written, loaded and tested on your computer.
>
> **Only use a computer without important data, and back up what you want to
> keep.** A driver that is not finished can crash the computer or damage files.
>
> - Read and sent, encrypted: the list of devices, descriptions of the hardware
>   by the firmware, and system messages. Names, serial numbers and network
>   addresses are removed before.
> - Published: the model of your computer and what worked or did not, so that
>   others know what to expect. Never your name.
> - Nobody can see your screen or your files, type on your computer or run
>   commands.
> - Drivers for disks, firmware, fans, voltages and charging are never loaded.
> - The computer signs out and restarts by itself when needed. A driver that
>   crashed is not loaded again by itself.
> - The visit ends after 8 hours at the latest, and at any time with **End**.
>   Drivers that were tried are gone then. At the end of a finished visit you can
>   choose to keep those that work. They then load at every start, also after
>   updates, and Device Manager can remove them.
> - **If the screen stays black or nothing moves for several minutes,** hold the
>   power button until the computer is off, and switch it on again. The visit
>   goes on without that driver.
> - Plug the computer in. A network cable is better than Wi-Fi, which you have
>   to choose again after every restart.
>
> Tested in a virtual machine only. This is the first version that does this on
> real computers.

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
