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

The x86-64 USB stack recognizes the E0:01:01 HCI interface. This transport
supports one full-speed adapter on UHCI. It runs command OUT and event IN
in two separate asynchronous queues. The controller must answer Reset
and Read BD_ADDR before it becomes ready. Initialization never enables
visibility, pairing or automatic discovery.

The Bluetooth tray, `/System/btmon`, starts with a new desktop's default
autostart list. Existing custom lists are preserved. Run
`devlist --bluetooth` to read the current state without transmitting
a command. Explicit Search starts classic inquiry. Results include
device class and name when provided, with an address fallback. The list
denotes discovery only. EHCI and xHCI interrupt support, BLE, vendor
firmware loading, ACL transport, pairing and audio profiles remain open.

### Reproduce

Run from the repository root. The standalone HCI tests exercise split headers,
payload fragmentation, full-size extended inquiry results, credit handling,
errors, retries, incomplete events and deadlines across tick wrap.

```sh
rustc --edition 2021 -O --test tests/network/bluetooth.rs -o build/bluetooth
build/bluetooth
rustc --edition 2021 -O --test tests/graphics/render_alpha.rs -o build/render_alpha
build/render_alpha
python3 tests/network/bluetooth_usb.py --tray
```

The Python test uses a populated x86-64 UEFI image, OVMF, KVM, a 1 GiB guest
and QEMU with `piix3-usb-uhci` and `usb-redir`. Use `--image`, `--qemu`,
`--ovmf` and `--logs` to override paths. Its synthetic full-speed HCI endpoint
speaks usbredir to QEMU over a temporary Unix socket. There is no host USB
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
