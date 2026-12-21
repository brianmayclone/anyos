# Internet access in AVM

A firmware-booted guest gets a USB Ethernet adapter managed by its built-in Remote NDIS driver. No guest tools are required for the tested Debian and Windows Server installations. Allow network access for AVM when prompted by anyOS. A working connection on the anyOS host is required for external requests.

Every AVM process has its own private IPv4 segment. DHCP gives the guest `10.31.0.2/24` with router and DNS server `10.31.0.1`. Two guests can use the same address because they have separate network segments. Ethernet broadcasts remain in their originating guest. The gateway answers ARP and ICMP echo for its address. It uses the host DNS server for UDP queries and anyOS sockets for public IPv4 TCP and UDP traffic. No physical NIC is assigned.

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

The adapter uses the second UHCI controller because Windows only enumerated two root ports on the first controller. The first controller carries the keyboard and absolute pointer. Direct kernel boot currently disables PCI discovery and has no network adapter.

The gateway provides outbound IPv4 connectivity. It has no incoming port forwarding, bridging, access to the host subnet, IPv6 routing, or external ICMP relay. DNS uses UDP. Fragmented IP packets are unsupported. Each guest has up to 32 UDP mappings and 24 TCP streams. Idle mappings expire after 30 seconds for UDP and 120 seconds for TCP. Each TCP stream keeps up to twelve response segments in flight, bounded by the advertised guest receive window. Connection setup on the network worker can delay other outbound requests without blocking the virtual CPU.

## Validation

Debian 13.8 Xfce and Windows Server 2022 Standard Evaluation with Desktop Experience booted from installed virtual disks. Both received a DHCP lease, resolved example.com, and completed HTTPS with normal certificate verification. Windows returned HTTP/1.1 200 and downloaded the page. Debian returned HTTP/2 200 and completed a separate 137 KiB Debian archive metadata transfer. Both guests repeated the HTTPS test successfully with the adapter and speakers on the second USB controller.

Run the packet and USB transfer tests with

```sh
cargo test --locked -p avm --lib --target x86_64-unknown-linux-gnu
```

The tests include configuration, negotiation and bidirectional Ethernet transfer against the anyOS USB host driver. The guest tests above exercise the native network worker.

### Transfer check

Run the following command three times inside the Debian guest and compare the average download speed reported by curl for each transfer.

```sh
curl --max-time 25 -o /dev/null https://deb.debian.org/debian/dists/stable/InRelease
```

With a 137 KiB response, Debian 13.8 Xfce on a 3 GiB, two-vCPU AVM guest measured 39 KiB/s before the changes and 51 KiB/s with a TCP sliding window alone (medians of three transfers each). After the UHCI controller also allowed reclamation loops to service the next transaction in the same frame, the three measurements were 454, 267 and 536 KiB/s. This small transfer includes connection setup, DNS and TLS. It is a regression check on one test host, not a sustained bandwidth guarantee.
