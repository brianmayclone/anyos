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
was issued. The terminal test compares the actual tab pixels across a
border click, resize, restore and partial repaint.
