# WLAN on x86-64

## Supported paths

The Network tray combines Ethernet status, adapter control, addresses and
lease renewal with the Wi-Fi network list. The legacy `/System/wifimon`
launcher opens the same menu. Bluetooth has its [own tray](../network/README.md).
A detected device is shown separately from an operational radio.

* The menu groups equal byte-string SSIDs by advertised security mode and
  prefers a connected AP or the strongest signal in a group. It displays
  unsupported profiles without offering an unusable password prompt.
* A successful personal association with auto-join enabled creates an
  session profile and attempts to save it to the system keyring. The tray
  looks up profiles by observed SSID and security mode. Each
  attempt selects an observed BSSID. Failure, an open network with the
  same name and stale driver events cannot create a saved profile.
* With the tray closed and no known network in memory, a disconnected
  radio retries every 30 seconds. Opening the tray or having a known
  profile reduces the interval to 15 seconds. The tray never scans over
  an active association. A lost connection triggers a new scan. Failed attempts have a 30-second
  backoff. Explicit disconnect disables auto-join until a deliberate
  reconnect or a Wi-Fi off/on cycle. Forget removes the session entry.
  Passwords are never written to the registry by the tray. Closing the
  session clears the in-memory profiles. Forget also requests removal
  from the keyring.
* The radio management API is in `kernel/src/net/wifi.rs`. A driver must
  provide unique static adapter state, send nonblocking work to its worker,
  and carry the generation through all callbacks. The worker must cancel
  stale jobs and close the data port on disconnect or error. Association
  alone does not authorize network traffic.
* Device discovery for Intel, Atheros and RTL8188EU currently has no
  production adapter implementing the complete radio contract. Firmware,
  radio transport, protected RX/TX, station integration and physical AP
  tests remain open. No example networks are included in the live menu.

The allocation-free decoder shared by the kernel and userspace is in
`libs/libwifi/src/security.rs`. Protocol processing lives in the optional
station library. The protocol self-test uses public fixed test vectors.
The [EAP-TLS checks](EAP-TLS.md) exercise a separate client and server
offline. They do not configure an enterprise network or contact a RADIUS
service. Treat this code as experimental until the complete radio path
and cryptography have been independently validated.

## Against a real access point, without a radio

`tests/wifi/hostapd/run.sh FOLDER` joins networks of hostapd 2.11 with the
client that the Intel and Realtek drivers use. Both run on the host and
exchange 802.11 frames through a pipe. No network interface takes part. The
source of hostapd (BSD) is not in the repository: unpack
`https://w1.fi/releases/hostapd-2.11.tar.gz` and name its folder. Every line
of `CASES` in `hostapd/src/main.rs` is one network: WPA2, WPA2 beside WPA,
TKIP for group frames, transition mode, required management protection, SAE
with both methods, wrong passwords, lost frames, renewed group keys and
forged farewells. This proves the exchange, not a radio or its driver.

## Reproduction

Use an x86-64 build with a populated Cargo cache, QEMU with KVM and OVMF,
Python 3 and Pillow. Additional TLS prerequisites are listed in EAP-TLS.md.
Run in the project root. Each Python test uses a disposable disk snapshot
with networking disabled.

```sh
cargo test --locked --offline -p libwifi --features bearssl
python3 tests/wifi/guest.py
python3 tests/wifi/guest_tls.py
python3 tests/wifi/panel.py
python3 tests/graphics/terminal_tabs.py
```

The panel test builds a temporary copy of netmon with
`--cfg netmon_test_radio` in a separate target directory. Only a disposable
overlay on the shared UEFI baseline receives this executable. The first
scan returns no networks. The test waits for the next scan to discover
networks before opening the menu. It then drives the desktop
via QMP, checks eight identical password dots, waits for a successful join
and a simulated link loss, then requires a second confirmed association.
After a manual disconnect it requests a scan and checks that no third join
was issued. With any password but `test1234` every simulated network refuses
for another reason, to look at the messages by hand. The terminal test compares the actual tab pixels across a
border click, resize, restore and partial repaint.

## Software WPA2 data path

The `ccmp` case in `wifi selftest` uses `Target::software_wpa2`. It confirms
the four-way exchange, then checks the station against MPDUs independently
encoded with Python cryptography AESCCM and the public test keys. It tests
unicast TX, non-QoS and QoS RX, group RX, the initial group sequence counter,
duplicate rejection, integrity failures and closed ports before and after
association. Only the optional station feature links RustCrypto CCM.

The worker must deliver complete, ordered three-address data MPDUs without
FCS or padding. It must keep the association ID with queued packets, handle
EAPOL separately and disconnect on failure. Reusing an occupied key slot
requires a new association. Aggregation, fragments and protected management
frames are unsupported in this mode. This is a protocol test with a
disconnected radio. Physical association and DHCP still need a native radio
worker with verified TX limits and access to a test AP.

The same case also exercises the station worker from open-system
authentication through a privacy-enabled association, all four EAPOL
messages, port authorization, protected bidirectional traffic and deauth.
A synthetic adapter verifies the ordering of radio operations. Negative
checks include a stale generation, a failed TX and a setup timeout.
A production worker must call tick regularly even if there is no RX, call
disconnect before disposal, and implement Radio with generation-bound
operations. Channel selection, rate policy and regulatory limits remain
the responsibility of the device driver. This path targets 2.4 GHz legacy
rates and does not implement protected group rekeying.
