# anySonar IPv6 and dual stack

Tracking: #1173. IPv4 and IPv6 share the device inventory. A device has a local
`device_id` and bounded address observations; addresses and names are not device
identities. Same-link, observed unicast MAC evidence can join addresses. An
unresolved identity remains separate. Changing an IPv6 address does not create
another device when the same-link evidence is present.

## Addresses and scans

Inputs accept compressed IPv6, bracketed literals and interface names, for
example `2001:db8::7`, `[2001:db8::7]`, or `fe80::7%eth0`. IPv4-mapped IPv6 is
normalized to IPv4 before family checks. Link-local literals require a zone;
unsupported zones fail before sending. Interface names are persisted and
resolved at runtime rather than persisting a numeric kernel interface ID.

Ping and port scans have Automatic, IPv4 and IPv6 selections. Explicit family
selection does not fall back. Automatic single-target resolution prefers IPv4
when configured and IPv6 otherwise; the selected address is displayed. Automatic
multi-target resolution includes both A and AAAA candidates, with shared host,
probe and worker limits. The limits are checked again after name resolution.

IPv6 CIDRs filter finite, recently observed inventory/NDP candidates. No IPv6
prefix is enumerated. The form previews concrete address and unresolved-name
counts before starting. NDP is a bounded neighbor cache, not a complete census or
proof that a cached host is alive. Expired and restored IPv6 observations do not
cause continuing probes without fresh evidence. Unknown privacy-address status
is retained as unknown.

The radar displays devices, not one row per address. Device details list the
addresses and allow selecting one for tools. The port graph joins addresses with
proven device identity, while port satellites and findings remain address-specific.
Its All/IPv4/IPv6 filter changes the view without dropping results. Port history
keys include the interface for link-local addresses. Wake-on-LAN continues to
require an IPv4 broadcast path and reports its limitation for IPv6-only targets.
Opening an IPv6 service copies a correctly bracketed, scoped URI and explains
the destination application’s missing verified IPv6 launch support.

## Persistence

`state.json` schema 2 reads schema 1 and adds device IDs and address lists without
removing legacy metadata, settings or history. The exact schema-1 bytes are saved
as `state.json.v1.bak` before migration can be written. An existing different
backup, backup failure, malformed state or unknown future schema prevents
replacement of the original. Addresses loaded from disk start unconfirmed.

Network keys use the active link, local adapter MAC and observed router identity,
with an explicitly unconfirmed gateway fallback. IPv4/IPv6 prefixes are not
identity evidence. A confirmed router identity keeps the context stable across
prefix changes. Without that evidence, distinct networks are not automatically
claimed to be the same network. Device telemetry is keyed by device ID; legacy
MAC-keyed telemetry is consumed once during migration.

Port history has its own schema: schema 3 adds persistent scoped keys and reads
schemas 1 and 2. Unscoped legacy link-local results are not silently assigned to
the currently active interface. Import normalizes mapped addresses and merges
only equal scoped keys.

## Diagnostics and discovery

The health check separately records configuration, router, DNS transport, A,
AAAA, and actual external reachability. A successful AAAA lookup is not treated
as an IPv6 Internet connection. Not configured, not tested and failed are distinct.
Missing IPv4 does not make a successful IPv6-only check fail. External probes
remain governed by the Internet-tests option.

DNS supports UDP/TCP over either family and IPv6 reverse lookup through
`ip6.arpa`. IPv6 mDNS uses `ff02::fb` with Hop Limit 255; SSDP uses `ff02::c`
with Hop Limit 1. Bounded queries request legacy unicast replies on ephemeral
ports, so this is active browsing, not subscription to unsolicited multicast
announcements. AAAA records and the receiving interface are retained. Descriptor
fetches stay at the replying local host and do not follow redirects.

IPv6 traceroute sends ICMPv6 Echo Requests with the requested Hop Limit. Echo
replies, Time Exceeded and Destination Unreachable quotes must match a private
pending probe, including identifier, sequence, source, target and namespace.
Queues are bounded; another task cannot read the results. Traceroute replies do
not enter the ordinary ping queue. An unreachable response is not reported as
successful arrival at the destination.

## Scoped kernel API

The current kernel has one active physical Ethernet routing backend. Runtime
interface 1 identifies that backend; interface 2 is loopback. Arbitrary additional
configured interface names are **not** additional routing backends. The scoped
API rejects unsupported IDs and physical access from isolated namespaces. It does
not claim simultaneous routing over two physical adapters. Testing two real
physical links remains necessary when the kernel gains those backends.

The backward-compatible `SYS_NET_CONFIG` extensions are:

| Operation | Input | Result |
|---|---|---|
| 12 | Existing 32 × 28-byte NDP buffer | `[IPv6:16, MAC:6, age_ms:u32le, interface:u16le]`; new fields occupy previously reserved bytes |
| 29 | Scoped operation block | ICMPv6 ping RTT in kernel ticks |
| 30 | Scoped operation block | IPv6 TCP socket handle |
| 31 | Scoped operation block | IPv6 UDP bytes sent; source port must belong to the caller |
| 32 | `[port:u16le, capacity:u16le, interface:u32le, output:u64le]` | Datagram header `[source:16, source_port:u16le, length:u16le, interface:u32le]`, then payload |
| 33 | `[target:16, interface:u32le, timeout_ms:u32le, sequence:u16le, hop:u8, reserved:5]` | Same 32-byte buffer: `[source:16, kind:u8, reserved:3, rtt_us:u32le, reserved:8]` |

The 40-byte scoped operation block is `[target:16, interface:u32le,
timeout_ms:u32le, port_or_sequence:u16le, source_port:u16le, length:u32le,
data:u64le]`. For UDP, the timeout field carries Hop Limit (1–255). Ping/TCP
use milliseconds, bounded by the kernel. Existing IPv6 syscalls retain their
original layouts. New native wrappers live in `libs/stdlib/src/net.rs`.

## Validation

Host tests compile production parsers, migration/inventory code, history model,
health aggregation and ICMPv6 quote decoder without network access. Build the app
and kernel for their actual anyOS targets as well.

`tests/network/ipv6_scoped.py` builds a native probe and injects only that probe,
the changed kernel and optionally anySonar into a private shared-baseline overlay.
It records the baseline manifest and injected paths and checks loopback ping,
interface rejection, UDP ingress metadata, TCP, traceroute and namespace isolation.
The optional `--wire` case exchanges 4096 bytes in each direction with a private
IPv6 host echo server through the virtual NIC, also checking SLAAC and NDP.
It does not access external Internet targets. The overlay helper updates both the
data partition and the UEFI ESP kernel, and the runner checks the loaded size.
This is a smoke test, not a substitute for
IPv4-only, IPv6-only, dual-stack, two-link, DNS, discovery and reference-tool
acceptance in an isolated network.

### Verified working-tree round

Baseline commit: `56b108d8f9b67c2bdf83367ed4b67fdd07cc5c88` (clean UEFI).
All twelve `tests/anysonar_*.rs` host suites and native application/kernel release
builds passed. The native VM probe passed scoped ping, UDP ingress, 4096-byte
loopback TCP, traceroute, namespace rejection, IPv4 TCP regression and 4096-byte
TCP echo over the virtual NIC, followed by a successful anySonar GUI startup.
This exposed and fixed native IPv6 TCP payload
routing (#1354) and NDP wire interoperability (#1358) in the working tree.

NDP transmission follows [RFC 4861](https://www.rfc-editor.org/rfc/rfc4861.html):
Hop Limit 255, consistent source/pseudo-header address, and no Solicited flag on
multicast DAD advertisements. Trace probes share per-user and system in-flight
limits across both address families, plus the existing trace rate limit.

Physical multi-adapter tests and the full isolated reference-network matrix
remain outstanding; this round does not claim those environments were verified.

### IPv6 receive and DNS checks

IPv6 ingress drops physical packets with loopback addresses. ICMPv6 and UDP
checksums are verified before dispatch to consumers. NDP checks include physical
ingress, initial namespace, Hop Limit 255 and code zero. These checks do not
authenticate a neighbor. Keep the same-link identity rules for device merges.

The application resolver can send both A and AAAA requests to a configured IPv6
DNS server. It follows up to eight answer records along a CNAME chain and checks
the owner name. The application DNS client matches the echoed question, class,
type and transaction ID over UDP and TCP. A truncated reply needs a complete
TCP response. The system resolver remains a separate path on IPv4 networks.

Use `--wire --ipv6-only` with the native runner to disable IPv4 on QEMU's
virtual network. IPv4 loopback remains available for the local regression test.
The GUI check verifies the first window frame only.

### Health and radar completion

Health uses separate IPv4 and IPv6 step cards and ping series. DNS transport,
A/AAAA answers and measured Internet reachability remain separate evidence;
portal warnings survive aggregation. Disabled external tests and link-local-only
IPv6 are reported as untested external connectivity. Cancellation clears active
steps in both families. Existing IPv4 health timelines retain their legacy
subnet keys; IPv6-only checks use the network identity key, leaving ambiguous
legacy `0.0.0.0/0` entries untouched. Automatic rechecks include DNS, prefix, link-local and
interface changes, including changes observed while another check is running.

Radar preserves the age supplied by NDP rather than renewing cached evidence on
each read. Same-link MAC evidence merges provisional discovery addresses without
duplicating devices; stale cache observations cannot reclaim a freshly reassigned
address. IPv6-only scans avoid ARP, retain their saved inventory and show scoped
addresses in the radar and device details.

`tests/network/anysonar_dual_stack.py` exercises the actual health and radar
workers in restricted QEMU networks. It records the baseline and injected hashes;
run with and without `--ipv6-only`. This checks local configuration and router
reachability with external probes disabled; it does not establish Internet,
physical multi-link or reference-DNS interoperability.

Completion validation: 208 host tests in 28 suites and the x86-64 application
release build passed. Both native restricted-network runs passed local health,
scoped inventory and cancellation checks using the same final executable.
Completed health, scrolled history and radar screenshots were visually checked.
Dual-stack DHCP in restricted slirp omits a gateway, so that fixture explicitly
sets only the virtual default route to `10.0.2.2`; no Internet access is enabled.

Baseline: clean UEFI `56b108d8f9b67c2bdf83367ed4b67fdd07cc5c88` with the
previously verified scoped IPv6 kernel (SHA-256
`ce7e5cf82c90e2c480c2058bb662645da0f3da536e615f97649b8876f7bd97c1`).
No kernel source changed in this completion round. A fresh shared-baseline build
was attempted but blocked by the independent aggregate build failures #1427 and
#1593; the existing immutable baseline was retained. Full external-service and
physical multi-adapter acceptance remains open in #1173.

## Independent physical links

Multi-adapter implementation is tracked in #1604. The current registry replaces
its primary NIC. Independent interface identity must reach driver TX/RX,
configuration, NDP and socket matching before two simultaneous links can be
claimed. Configuration-file names or a second emulated NIC are insufficient.

Reference acceptance requires isolated E1000/VirtIO links with identical
link-local peer addresses, distinct prefixes, correct source/receive scope,
NDP expiry and namespace tests. Physical acceptance requires a dedicated anyOS
system with two connected NICs. The build host active network adapter is not a
disposable test device.

## Reference DNS/HTTP acceptance

`tests/network/anysonar_reference.py` runs the production health worker against
local DNS, HTTP and TCP peers in a new Linux user/network namespace. Its only
network device besides loopback is a private TAP; there is no external route.
The native setup probe applies the static interface data only inside the guest.
The test mode requires the exact fixture configuration, uses fixed `.test`
names and private destinations, and leaves normal probe destinations unchanged.

Run each family with an app and the scoped kernel from the same recorded test
round (substitute the local build outputs):

```sh
python3 tests/network/anysonar_reference.py --base build/common-base/current \
  --kernel "$SCOPED_KERNEL" --app "$ANYSONAR_BINARY" \
  --output build/sonar-reference-dual --family dual
```

Repeat with `--family ipv4-only` and `--family ipv6-only`, using a separate output
directory. The matrix covers valid answers, NXDOMAIN, silent DNS, mixed-family
DNS failure, HTTP redirects, HTTP errors/timeouts, failed TCP, failed TCP plus
HTTP, cancellation and external tests disabled. Wire logs verify source family,
question names/types and HTTP requests; AAAA replies exercise DNS TCP fallback.
The disabled-test case requires no comparison, portal, HTTP or TCP443 requests.
Baseline metadata records the injected binary hashes. These are deterministic
reference-service tests, not physical multi-link or public-Internet acceptance.

Reference round verified: 31 native cases (11 dual-stack, 10 IPv4-only,
10 IPv6-only), 213 host tests across 28 suites, Python syntax checks and the
x86-64 release build passed. Per-case peer logs confirmed the actual family and
protocol traffic. The final executable remained byte-identical after integrating
upstream main (SHA-256
`7401c039aebac9a1b8dd29fc126b460a3fbe70c25b3246f080a19ddf3e6a03ce`).
The native tests used the documented clean UEFI baseline and scoped kernel above;
a baseline refresh was retried but the independent #1427 build blocker remains.

This round also fixed acceptance of incomplete DNS-over-TCP frames and non-IN
resource records. The multicast PTR path uses a separate mDNS parser that keeps
valid IN cache-flush support. Host regressions cover owner/CNAME matching, reply
class, DNS frame length and multicast compatibility. The physical two-link
backend and hardware acceptance remain open in #1604.
