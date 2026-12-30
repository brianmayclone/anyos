# Primary NIC receive ordering

Both a hardware interrupt and a socket poll can drain the driver's receive
queue. Previously each caller delivered its own batch after releasing the
driver lock. A second CPU could therefore deliver a later TCP segment before
the first CPU finished its batch. The dispatcher now queues both callers'
batches in removal order and lets one caller deliver them without holding
the queue or driver locks. ARP and ICMPv6 can still progress during recursive
address resolution. The software backlog is bounded at 2,048 pending frames.

## Host regression

Run from the repository root with the project's Rust toolchain. This checks
a competing thread, recursive ARP resolution and a fresh dispatch after the
queue empties.

```sh
rustc --edition 2021 --test tests/network/ordered_rx.rs -o build/ordered_rx
timeout 10 build/ordered_rx
```

## DMA rings on Intel IGC and Realtek RTL8125/RTL8168

These PCI drivers run in the kernel alongside E1000 and VirtIO-Net.
Their DMA descriptors carry bus addresses, while the CPU uses the kernel
physical mapping even when interrupted in an LXE or WXE address space.
Both interrupts and fallback polling feed the ordered primary NIC queue.

```sh
rustc --edition 2021 -O --test tests/network/ethernet_dma.rs -o build/ethernet_dma
timeout 10 build/ethernet_dma
```

The test exercises the driver code with mock MMIO and DMA pages above 4 GiB.
It checks TX and RX through ring wrap, invalid lengths, IRQ acknowledgement,
primary selection, duplicate probes and cleanup after allocation failures.
It does not exercise a physical PCI bus, hardware reset or interrupt routing.

## Guest regression

Start with a populated x86-64 build. The runner needs Python 3, clang, ld.lld,
QEMU with KVM and OVMF. Each run creates a private sysroot copy and a temporary
image, boots four vCPUs and 1 GiB RAM, then retains logs under
`build/tcp-download-*`. Use `--kernel PATH` to compare kernel ELFs with the
same userland. Additional switches include `--build`, `--ovmf`, `--qemu` and
`--smp`.

```sh
python3 tests/network/download.py --nic virtio-net-pci --max-gaps 0
python3 tests/network/download.py --nic e1000 --max-gaps 0
```

The host HTTP server listens on localhost. A native guest probe retrieves
4 MiB per connection through QEMU user networking and checks every payload
byte against a stream-specific pattern. Each of four rounds runs one connection
followed by four concurrent connections, totalling 80 MiB. Timing uses the
guest's calibrated TSC because the timer interrupt can lag during heavy RX.
Throughput is the total payload divided by the median duration for each
configuration. Omit `--max-gaps` to measure a baseline with known reordering.
Gap counts depend on verbose kernel diagnostics being enabled.

### Local comparison

Example on one x86-64 Linux host with four KVM vCPUs and serial logging enabled.
Each throughput column gives MiB/s for the entire transfer.

| NIC | Delivery | Single stream | Four streams | TCP gaps | Recovered |
| --- | --- | ---: | ---: | ---: | ---: |
| VirtIO | Separate batches | 11.43 | 8.36 | 5,405 | 5,405 |
| VirtIO | Ordered | 67.01 | 72.12 | 0 | 0 |
| E1000 | Separate batches | 17.91 | 17.39 | 2,877 | 2,877 |
| E1000 | Ordered | 124.11 | 74.73 | 0 | 0 |

All transfers passed byte verification. Host load, NIC emulation and serial
logging overhead affect the measured rates. The probe isolates native TCP
receive performance. Web page loading also depends on network latency, TLS,
resource scheduling and rendering.

## USB Bluetooth

The x86-64 USB stack recognizes a standard E0:01:01 HCI interface
with one interrupt IN endpoint and a bulk endpoint in each direction.
UHCI supports full-speed adapters. xHCI supports full and high speed,
including single-transaction interrupt packets up to 1024 bytes at high
speed. Only one adapter can be active. After Reset and Read BD_ADDR, the
driver reads local features and configures the event mask. Controllers
with RSSI support receive Write Inquiry Mode for signal strength or extended
results. If a controller rejects an optional setting as unsupported, the
driver keeps the standard inquiry mode selected by Reset. A missing reply,
invalid feature data or an LE-only controller prevents Classic readiness.
Initialization does not start discovery.

Run `devlist --bluetooth` to see the HCI state, USB vendor and product ID,
host controller and endpoint descriptors. This reads cached metadata
without starting a scan. If no HCI interface exists, unbound vendor-specific
interfaces are listed separately to assist diagnosis. They can belong to
unrelated hardware. Do not select a Bluetooth driver from the laptop model
alone.

Use Search in the Bluetooth menu to start Classic inquiry. A discovery
result does not establish a connection. See the [Bluetooth subsystem](../../docs/architecture.md#bluetooth-subsystem)
for pairing, HID and audio limitations. Vendor firmware loading and BLE
are outside this test.

### Reproduce

Run from the repository root. The standalone HCI tests exercise split headers,
payload fragmentation, full-size extended inquiry results, credit handling,
errors, retries, incomplete events and deadlines across tick wrap.

```sh
rustc --edition 2021 -O --test tests/network/bluetooth.rs -o build/bluetooth
build/bluetooth
rustc --edition 2021 -O --test tests/network/bluetooth_endpoints.rs -o build/bt-endpoints
build/bt-endpoints
python3 tests/network/bluetooth_usb.py --xhci --query
python3 tests/network/bluetooth_usb.py --high-speed --query
rustc --edition 2021 -O --test --extern libpixel=build/ci-tests/rust/liblibpixel.rlib tests/graphics/render_alpha.rs -o build/render_alpha
build/render_alpha
python3 tests/network/bluetooth_usb.py --tray
```

The Python test uses a populated x86-64 UEFI image, OVMF, KVM, a 1 GiB guest
and QEMU with `piix3-usb-uhci` or `qemu-xhci` and `usb-redir`. Use `--image`,
`--qemu`, `--ovmf` and `--logs` to override paths. The synthetic adapter
defaults to full speed. `--high-speed` selects xHCI and advertises a 1024-byte
interrupt endpoint and two 512-byte bulk endpoints. The adapter speaks
usbredir to QEMU over a temporary Unix socket. There is no host USB
passthrough or network interface. Each guest uses a private snapshot.

The first guest checks actual USB command bytes, a fragmented address reply,
unplug and reattachment while the OS runs. A second guest withholds the
response and must fail initialization and detach cleanly. The default needs
no login. `--query` also signs in using the isolated test image and checks
the CLI. `--tray` includes the CLI checks and requires the standard 1024×768
desktop, default pointer settings and default autostart. It finds the tray
icon, opens its panel, clicks Search, delivers three synthetic 257-byte
events in 8-byte USB packets, checks the rendered rows, clicks Stop and
verifies the corresponding HCI command. Serial output and PNG screenshots go
to `build/test-bluetooth/` by default. These tests cover the emulated transport
and UI. They do not measure radio performance or validate physical adapters.

## Native network namespace isolation

Use a built x86-64 anyOS tree, the project Rust toolchain with rust-src, KVM,
OVMF and QEMU. The runner compiles a private native Rust program against
`anyos_std`, boots a disposable image and runs it as root. No LXE installation,
external server or container runtime is needed. Guest serial logs remain in
`build/netns-*/guest.serial`. Use `--kernel PATH` to test a specific kernel.

```sh
python3 tests/network/namespaces.py
python3 tests/network/namespaces.py --nic e1000
```

The program saves the initial namespace with `net::namespace_open()` before
calling `net::namespace_unshare()` twice. It holds TCP listeners and UDP queues
on 127.0.0.1 port 29741 in all three stacks. It checks same-stack bind
conflicts, failed connections to listeners in other stacks, marked TCP
requests and replies, and marked UDP datagrams drained in reverse stack order.
Each private stack must resolve localhost and exchange ICMP echoes over
IPv4 and IPv6. TCP and UDP to the initial stack's DHCP-assigned NIC address
must fail. A spawned native process checks its inherited namespace and sends
a marked datagram while its parent switches back to the initial stack.

The probe returns via `net::namespace_enter(saved_fd)`, closes each handle
with `fs::close`, checks stale handles and cycles through 132 more stacks to
expose leaked references. It verifies the original sockets still work and the
IPv4 configuration is unchanged. The last checks drop privileges in the test
process and require both namespace creation and switching to fail. Success
requires `NETNS_NATIVE_OK` and exit status zero. To separately exercise the
initial stack over the virtual NIC, run the TCP download regression above.

## IPv4 forwarding

Forwarding starts disabled. An administrator in the initial network stack
can change `/proc/sys/net/ipv4/ip_forward`. The current router uses the
primary Ethernet link, its connected prefix and the configured default
gateway. It preserves IP addresses, decrements TTL and recalculates the
header checksum. It drops packets with IPv4 options and does not fragment
oversized packets. It provides neither a bridge nor address translation.

The host regression uses the kernel Ethernet, ARP and IPv4 code with a
capture-only network device. It checks direct and default routes, ARP
resolution and expiry, ICMP time exceeded, checksums and local delivery.
The LXE namespace probe checks permissions and restoration in a disposable
guest with forwarding initially off.

```sh
rustc --edition 2021 --test tests/network/forward.rs -o build/forward
build/forward
```

### Native IPv6 and IPv4 regression

Run the probe against the published UEFI kernel from the repository root.

```sh
python3 tests/network/ipv6_scoped.py --output "$(mktemp -d)" --wire
```

The default overlay adds the test program and retains the shared kernel.
Use `--kernel PATH` only when testing a replacement flat kernel. The run
records the baseline commit and injected files in `baseline.json`.

The loopback checks include IPv4 TCP and a 4096-byte IPv6 transfer.
With `--wire`, the guest also sends a 4096-byte pattern through the virtual
NIC to an IPv6 echo server bound to host loopback. Both endpoints check
the bytes. Look for `IPV6_WIRE_OK` and `IPV6_SCOPED_OK` in `verify.log`.
Omit `--wire` to run with restricted networking and skip the host echo.

## Programs that end while they receive

Whoever polls the network delivers the frames of all programs. A program that
is ended in the middle of that must not take the network with it.
`ended_receiver.py` ends four receiving programs in each round and then asks
for a file again. The parent checks HTTP status 200, the full 64-byte
pattern and EOF. It retries once after a failed round probe and reports
the first error with the round number. Codes 1 and 2 mean connect and
send failure, 3 incomplete headers or missing EOF, 4 wrong status or data,
5 headers without a body and 6 a short body. The initial check has no retry.
The final `ENDED nnnnn redo` count must match the individual retry reports.
Logs from earlier versions lack this total and cannot establish a retry count.
The test records worker takeovers separately. It cannot establish that each
child was receiving at the instant it was killed. Both
tests run on an overlay of `build/common-base/clean`, `--kernel` puts another
kernel into it.

```sh
cc -std=c11 tests/network/probe_fetch_test.c -o build/probe_fetch_test
build/probe_fetch_test
python3 tests/network/test_ended_receiver.py
python3 tests/network/ended_receiver.py --nic e1000 --rounds 500
```

## Endurance

`soak.py` sends and receives for 15 minutes with pauses of 5 to 130 seconds
in between. The first transfer after each pause has to work at once, and every
byte is compared. Adapters: `virtio-net-pci`, `e1000`, `e1000e`, `igb`,
`pcnet`, `rtl8139`. No emulator has a RTL8168, so this says nothing about it.

```sh
python3 tests/network/soak.py --nic e1000e
```

Both tests take `--windows FOLDER` to put a Windows driver package in charge of
the adapter, `virtio-net-pci` or `e1000e`:

```sh
python3 tests/network/soak.py --nic virtio-net-pci --windows third_party/virtio-win/netkvm
```
