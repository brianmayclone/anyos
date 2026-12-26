# Networking in AVM

A firmware-booted guest gets an Intel PRO/1000 MT network card (82540EM, PCI `8086:100e`). Linux, the BSD systems and Haiku ship its driver, so no guest tools are required. Debian 13.8 and Alpine 3.25 have been tested with it. Windows has not been tested since this card replaced a USB adapter on 25 December 2026. Allow network access for AVM when prompted by anyOS. A working connection on the anyOS host is required for external requests.

## Choose networks for a machine

Open **Settings** of the machine and scroll to **Network**. Each firmware-booted guest can use two independent cards. Choose a different network for each connected adapter. Existing profiles default to NAT on the first adapter and Off on the second.

| Mode | Guest connection |
| --- | --- |
| Off | No network card in that slot |
| NAT | Private IPv4 Internet connection through the anyOS host |
| LAN 1 | Isolated virtual Ethernet segment with DHCP in `10.32.1.0/24` |
| LAN 2 | Separate virtual Ethernet segment with DHCP in `10.32.2.0/24` |

For guest-to-guest communication, choose the same LAN on two guests under the same anyOS user account and network namespace. The two guests must have separate writable disk images. Start the second machine from another AVM window. A system that was installed with the earlier USB adapter may still wait for its old interface name. On Debian, change it in `/etc/network/interfaces`. Run `ip -br addr` or `ipconfig` to see its assigned address, then ping that address from the first guest if the guest firewall permits it. Addresses are allocated when an adapter attaches and can change on subsequent boots. The private LAN supplies neither a default route nor DNS. Adding a private LAN therefore keeps the NAT route available on a second card. No traffic from the virtual switch goes directly to a physical interface.

For CLI profiles, `nics=1,2` selects NAT and LAN 1. Values 0, 1, 2 and 3 mean Off, NAT, LAN 1 and LAN 2 respectively.

## Fast network

**Fast disks and network for Linux** in the settings replaces both cards by virtio cards. New Linux machines with a new disk have them from the start. The cards keep their slots and addresses, so an installed system keeps the name of its interface. In a profile the key is `network=virtio`. Windows has no driver for them.

The guest hands over up to 64 KiB at once, and AVM splits them into frames and fills in the checksums. The card is `bin/avm/src/vm/virtio/network.rs`. It shares `net/segments.rs` with the PRO/1000 card.

Alpine 3.25 with four processors, 26 December 2026, AVM itself inside a virtual machine on a busy computer:

| | PRO/1000 | Virtio |
| --- | --- | --- |
| Download of 12.7 MB over HTTP, three times | 1.3, 2.3 and 1.6 s | 1.0, 1.3 and 1.0 s |
| Upload of 20 MB over HTTP, twice | 12.0 and 11.0 s | 14.0 and 10.1 s |
| Ping of the gateway, average of 50 | 1.2 ms | 0.7 ms |

The computer itself took 1.4 s for the download and 11 s for the upload, so the connection sets the limit. The files had the right SHA-256 digest. For both cards, a frame that arrives now wakes the guest, and a frame that it sends wakes the worker of AVM. Before that, both looked for frames every few milliseconds. Debian 13.8 with Xfce and UEFI obtained its address with the virtio card. A virtio card on LAN 1 or LAN 2 has not been tested.

## NAT

Each NAT adapter has its own private IPv4 segment. DHCP gives the guest `10.31.0.2/24` with router and DNS server `10.31.0.1`. Two guests can use the same address because they have separate network segments. Ethernet broadcasts remain in their originating guest. The gateway answers ARP and ICMP echo for its address. It uses the host DNS server for UDP queries and anyOS sockets for public IPv4 TCP and UDP traffic. No physical NIC is assigned.

## Check the connection

On Debian, open a terminal and run

```sh
ip -br addr
ip route
ping -c 1 10.31.0.1
getent ahostsv4 example.com
curl -I --max-time 15 https://example.com
```

On Windows Server, open Command Prompt and run

```bat
ipconfig
nslookup example.com
curl.exe -I --max-time 15 https://example.com
```

On both systems, look for the lease and default route, one or more resolved addresses, and a successful HTTP response. DNS and HTTPS should be checked separately. Pinging a public host does not test the socket gateway.

## Current limits

The cards occupy PCI slots 5 and 7. Direct kernel boot currently disables PCI discovery and has no network adapter.

The gateway provides outbound IPv4 connectivity. It has no incoming port forwarding, bridging, access to the host subnet, IPv6 routing, or external ICMP relay. DNS uses UDP. Fragmented IP packets are unsupported. Each guest has up to 32 UDP mappings and 24 TCP streams. Idle mappings expire after 30 seconds for UDP and 120 seconds for TCP. Each TCP stream keeps up to 44 response segments in flight, bounded by the advertised guest receive window. Connection setup on the network worker can delay other outbound requests without blocking the virtual CPU.

## Validation

Debian 13.8 with the PRO/1000 card obtained `10.31.0.2` and answered pings to the gateway in 0.5 to 0.9 ms without loss. Three HTTPS downloads of 12.7 MB each ran at 4.0, 4.3 and 4.5 MB/s, on a computer whose own connection reached 2.8 MB/s shortly before. The driver did not reset the card. AVM itself ran inside a virtual machine for this test. Uploads with segmentation have only been checked by the unit tests of the card.

### Earlier results with the USB adapter

Debian 13.8 Xfce and Windows Server 2022 Standard Evaluation with Desktop Experience booted from installed virtual disks. Both received a DHCP lease, resolved example.com, and completed HTTPS with normal certificate verification. Windows returned HTTP/1.1 200 and downloaded the page. Debian returned HTTP/2 200 and completed a separate 137 KiB Debian archive metadata transfer. Both guests repeated the HTTPS test successfully with the adapter and speakers on the second USB controller.

With both NAT and LAN 1 enabled, Windows Server 2022 obtained `10.31.0.2`
on the first adapter and `10.32.1.2` on the second. Only the NAT adapter
had a default gateway. HTTPS still returned HTTP/1.1 200.

Two concurrent Debian 13.8 Xfce installations on one anyOS system used separate virtual disks. The first obtained `10.31.0.2` on NAT and `10.32.1.2` on LAN 1. It received all three ICMP replies from the second guest at `10.32.1.3` and an HTTP/2 200 response over the NAT connection. The second guest had no default route and received all three replies in the reverse direction.

Run the packet and card tests with

```sh
cargo test --locked -p avm --lib --target x86_64-unknown-linux-gnu
rustc --edition 2021 --test kernel/src/net/avm.rs -o /tmp/avm-switch && /tmp/avm-switch
rustc --edition 2021 --test tests/avm_manager.rs -o /tmp/avm-manager && /tmp/avm-manager
```

The tests include descriptor rings, broken addresses and lengths, segmentation and the switch. The guest tests above exercise the native network worker.

### Transfer check with the USB adapter

Run the following command three times inside the Debian guest and compare the average download speed reported by curl for each transfer.

```sh
curl --max-time 25 -o /dev/null https://deb.debian.org/debian/dists/stable/InRelease
```

With a 137 KiB response, Debian 13.8 Xfce on a 3 GiB, two-vCPU AVM guest measured 39 KiB/s before the changes and 51 KiB/s with a TCP sliding window alone (medians of three transfers each). After the UHCI controller also allowed reclamation loops to service the next transaction in the same frame, the three measurements were 454, 267 and 536 KiB/s. This small transfer includes connection setup, DNS and TLS. It is a regression check on one test host, not a sustained bandwidth guarantee.
