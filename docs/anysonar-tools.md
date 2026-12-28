# anySonar network tools

Issue #1381 covers the four new tool areas. The implementation uses existing
anyOS capabilities and established SMB/TLS implementations. Application and
kernel changes must be deployed together for share enumeration and capacity.

## Favorites and history

The star below a target field keeps the current entry as a favorite. Favorites
are one list for the whole app (at most 72). Each field shows the ones it can
work with: port scan, scan of several targets, ping, traceroute, DNS query, own
DNS server, subnet calculator, certificate check, LAN speed test and the search
for network drives. A single IPv4 address appears in all of them, a network only
where networks are allowed. The subnet calculator adds the prefix of the own
network, or /24 and /64. Removing a favorite removes it everywhere.

The history belongs to one field and is filled on every start. When a row has no
room for all entries, its last chip (`+N`) leads to the others.

`state.json` holds the list under `targets.favorites`. Lists per field from
earlier versions and exports (`targets.<field>.fav`) are read and joined with it
at the first change. The rules are in `book_rules.rs`, tests in
`tests/anysonar_book.rs`.

## Traceroute map and submarine cables

Open **Traceroute** and start a trace. On the flat map and globe, orange
dashes show a possible submarine crossing. Hover over a corridor to see its
cable and hop numbers, or over the legend to inspect the candidates together.

During the automatic globe tour, a green ring marks the current stop. The
route diagram and hop table highlight the corresponding hops in the same
colour. A stop can represent several hops in one location.

Matching uses two consecutive responding hops. Both need a city near a known
landing in the corresponding country, at least one city must come from a
router hostname, and the increase in minimum RTT must be plausible for the
crossing. The search uses a small offline catalogue. Several cables may fit,
and an unmarked ocean crossing can still use a submarine cable. The lines
show schematic routes. [Catalogue sources and methodology](../apps/anysonar/resources/sea-cables-sources.md)

## NAS and network drives


### Search multiple servers and ranges

Tracked in [issue #1455](https://github.com/brianmayclone/anyos/issues/1455).

The network-drive page has a separate search-target field and Start/Stop
controls. It uses the same IPv4 target syntax as the port scanner. Examples
are `192.168.1.10`, `192.168.1.10-192.168.1.30`, `192.168.1.0/24` and
`nas.local, 192.168.1.20, 192.168.2.10-192.168.2.15`. Separate targets with
commas, semicolons or whitespace. At most 1024 targets are accepted; duplicate
resolved IPv4 addresses are queried once. Hostnames resolve on workers.

The four workers discover guest-visible SMB shares through SRVSVC and NFS
exports through the TCP portmapper/mountd EXPORT procedure. Results arrive
incrementally in the Freigaben list. Selecting an SMB share copies its address
into the connection form. Enter the remaining mountpoint and account details
there, then connect. Entered credentials are never sent across a scanned range.
A server that requires authentication may appear without a share name; select
it and use the single-server share search with the intended account.

NFS export selection copies an `nfs://server/export` address into the form.
NFS services reachable on TCP 2049 without an advertised export list are shown
as server-only results. NFS mounting is still unavailable because anyOS has no
NFS filesystem backend. Finding an export does not guarantee this client has
permission to mount it. NFSv4-only servers commonly do not advertise mountd
exports; hidden or filtered exports cannot be listed. Discovery does not guess
export names or scan alternative RPC transports.

Search is IPv4-only, bounded to 2048 results and four workers. Stop prevents
further targets; the current server operation finishes first. A scheduling deadline of 120 seconds plus one second per input target
(maximum about 19 minutes) also prevents new targets, while synchronous SMB kernel
operations retain their existing timeout. RPC responses have bounded size,
fragment and entry counts. Timeouts, firewalls, authenticated-only enumeration
and UDP-only mountd may prevent complete results. Empty results therefore do
not prove that no network drives exist. No drive is mounted during discovery.

Range-discovery validation passed 18 host checks (target parsing, drive rules and
NFS wire parsing) and native mixed SMB/NFS discovery with four workers and
fragmented RPC replies. The frozen release is
`build/anysonar-drive-discovery/anysonar.app`; x86-64 and ARM64 builds passed.
Native output and baseline metadata are under
`build/anysonar-drive-discovery/native`. The UI range search, SMB/NFS result list
and selection into the connection form were also visually verified in
`build/anysonar-drive-discovery/native-ui`.


- Discover SMB servers from existing observations and enumerate their shares
  through IPC$/SRVSVC NetShareEnum. Requests are worker-backed and bounded.
- Connect guest or authenticated shares, resolving server hostnames. Authenticated
  mounts use the kernel's private per-user volume paths.
- Keep up to 32 connection definitions. A full list refuses a new distinct saved
  profile without deleting existing profiles. Invalid/oversized files are preserved.
  Passwords are optional keyring entries,
  identified with a SHA-256 digest of server, share and account. Definitions do
  not contain passwords. Password fields are masked and transient buffers wiped.
- Select, reconnect and remove definitions, select mounted volumes, open Finder,
  disconnect and refresh the volume list. All lists are paginated.
- Enable reconnect at login per definition. The compositor launches the same
  bundle in background `--reconnect` mode. Failures do not block login and are
  reported by notification. Disabling a saved definition works while offline. Authenticated reconnect
  requires a remembered secret. Login waits for network/keyring readiness with
  bounded deadlines and never retries failed server authentication. Legacy
  credential identifiers migrate after successful storage under the new key.
- Show total/free/used capacity with a warning from 90 percent. SMB capacity is
  a server-reported snapshot taken when connecting, explicitly labelled in UI.
- Recognize observed NFS/AFP servers. NFS mounting requires a future kernel
  client. AFP is detection-only, as specified by the roadmap.

Guest mount points are restricted to `/mnt/name`. The existing authenticated
SMB backend currently uses IPv4 server transport. Share replies are limited to
64 KiB, 16 fragments per response and 32 enumeration pages. These limits fail
explicitly rather than silently claiming a complete result.

## Speedtest

Choose one of three modes.

1. An existing directory, preferably on a network drive. A private temporary
   32 MiB file is written, read and removed. This includes filesystem/cache
   effects and is labelled accordingly.
2. Another anySonar instance. Start the explicit TCP test server on an
   unprivileged port and connect the client to it. Four streams exchange a
   versioned greeting before data. Both sides must use the same protocol version.
3. An explicitly confirmed custom `http://host:port/path` endpoint. GET serves
   a finite identity-encoded body with Content-Length. POST consumes the body
   and returns a successful HTTP response. Four streams measure both directions.
   No public provider is selected and no Internet measurement starts automatically.

Network tests exclude warmup data and transfer at most 32 MiB per stream per
phase, with cooperative 30-second phase limits. A dedicated ICMP sampler measures
baseline RTT, loaded RTT and loss without stalling data transfer. Missing ICMP
responses remain unknown. Blocking filesystem calls can delay cancellation.

Rates, completion flags, latency and network identity are retained for the last
64 measurements. The page shows recent results and throughput classifications.
`tests/network/anysonar_speed_endpoint.py` provides a local reference HTTP server.
HTTP mode is intentionally an explicit measurement endpoint, not a generic
web download client. HTTPS measurement and iperf3 compatibility are separate
future protocol additions.

## Everyday tools

- Calculate IPv4/IPv6 CIDR ranges or IPv4 dotted masks without enumerating them.
  Show masks, network/broadcast boundaries, usable IPv4 hosts and address counts.
  The address overview marks cached neighbors, gateway and the selected address.
- Probe one selected IPv4 address through the existing bounded ARP API. A missing
  response never establishes that an address is free. The DHCP allocation range
  is not exposed by the current system and is explicitly unknown.
- Compare A/AAAA/CNAME/MX/NS/TXT records from the system resolver with Cloudflare
  only after enabling that comparison. IPv6-only system DNS is supported.
  Report NXDOMAIN, HTTP status and port reachability without claiming worldwide
  availability. Resolver differences can result from CDNs, caching or filtering.
  Failed comparisons cannot clear an earlier finding.
- Inspect a complete TLS certificate chain using the established BearSSL X.509
  verifier. Check time, hostname or IP SAN, and trust relative to the selected CA.
  Show issuer, validity/expiry days, self-issued indication, TLS version and cipher.
  Scoped targets use the validated active-interface route. The certificate check
  does not change trust policy in other applications.
- An explicit PEM/DER CA file overrides the default system bundle. A bundled
  Mozilla CA set from curl is available when the system bundle is absent.
  Source, date and MPL licensing are recorded alongside the resource.
  Revocation status through OCSP/CRL is not fetched. Trust is relative to the
  configured anchors and the local clock, not a universal security guarantee.
- Copy complete tool output, including long TXT records. Export a combined
  diagnosis as text/Markdown or escaped HTML. It includes health, throughput,
  activity and security results. Activity runs retain network identity at completion,
including during export/import, and legacy records remain explicitly unknown. Sharing defaults to redacted output. Including
  destination data requires an explicit toggle. Reports do not include connection password fields or keyring secrets.

## Security overview

Findings are tied to the current network. Existing port scans and explicit DNS
and certificate checks supply evidence. Cached gateway MAC changes and the
current WLAN security configuration are checked passively while the watcher is
on. The watcher does not inspect arbitrary network packets.

The overview orders findings, explains remedies, records observation dates and
supports acceptance with a required reason, revocation and bounded score history.
Acceptance identity is stable across list updates. Stale observations become
historical and do not establish a current score. A missing or filtered response
cannot establish safety. Only currently checked areas contribute to the score.

The score and reports explicitly identify coverage gaps. This overview does not
implement the separate WLAN monitor-mode, Bluetooth/USB auditing, raw-packet
capture, active vulnerability/version database or port-forwarding auditor phases
of the broader roadmap. It makes no claims about those unexamined areas.

## Validation

Host suites are `tests/anysonar_*.rs`. Independent native VM runners use private
snapshots of the clean shared baseline and inject only changed artifacts.

- `tests/network/anysonar_tools_acceptance.py` checks native subnet/security logic,
  filesystem I/O and four-stream HTTP/LAN transfers with local fixtures.
- `tests/network/anysonar_nas_acceptance.py` checks share enumeration, mount,
  file I/O, capacity and unmount. Its authenticated mode adds keyring and saved
  reconnect-policy checks against a configured test account.
- `tests/network/anysonar_tls_acceptance.py` checks a valid intermediate chain,
  wrong hostname and expired certificate inside anyOS.
- `tests/network/anysonar_pages.py` captures each new page.
- `tests/anysonar_certificate_validation.py` checks the BearSSL adapter on the host.

Native tests use clean baseline `56b108d8f9b67c2bdf83367ed4b67fdd07cc5c88`.
Actual results and baseline manifests are recorded in each runner's output folder.
The final coordinated artifact hashes are in `build/anysonar-final-verification/artifacts.json`.
Physical NAS/WLAN hardware requires separate acceptance in those environments. The aggregate workspace build has an unrelated libwxecore
PE32 MSI linker failure. The targeted app, compositor and kernel builds are the
relevant build checks for these changes.

### Completed verification round

- 171 host tests across 23 suites passed.
- Native guest and authenticated SMB enumeration, mounting, file write/read,
  server capacity and unmount passed. Keyring roundtrip and offline reconnect
  flag persistence passed.
- Native filesystem, four-stream HTTP download/confirmed upload and four-stream
  LAN transfers passed. The final ICMP run sent 65 probes with no loss and
  recorded 300 microseconds baseline and 5000 microseconds maximum loaded RTT
  against the local reference endpoint. These are fixture results, not Internet
  performance claims.
- Native TLS intermediate-chain validation passed. Wrong hostname and expired
  certificate were rejected.
- All four pages opened successfully. Scrollable forms and result panels were
  captured and visually inspected after layout corrections.
- x86-64 app, compositor, default Ninja kernel target and AArch64 app release
  builds passed. No ARM hardware runtime acceptance is claimed.

Reference outputs are `build/anysonar-nas-auth-acceptance`,
`build/anysonar-speed-icmp-final`, `build/anysonar-tls-acceptance-4` and
`build/anysonar-pages-verified`. The later UI/privacy refinements were rebuilt
and the final pages captured separately from the earlier native service runs.

Cold-boot login acceptance passed through the real bundle/keyring namespace with
the new compositor. The helper waited for keyringd and connected the signed
share. A later process validated file I/O and capacity. Results are in
`build/anysonar-nas-login-acceptance-proxy`. Final credential migration and
malformed/oversized definition preservation passed in `build/anysonar-nas-auth-final`.

The final work-conserving throughput loops were verified again in
`build/anysonar-speed-release`. They wait only on absent I/O progress, retaining
the same transfer bounds and cancellation behavior. The final x86-64 bundle and
ARM64 release build were regenerated after all source changes.

### Isolated release acceptance

The final isolated release is `build/anysonar-release.app`. Its executable is
byte-for-byte identical to `build/anysonar-release.bin` (2096408 bytes). All four
native acceptance runners passed with this exact binary. Their outputs are
`build/anysonar-isolated-auth`, `build/anysonar-isolated-speed`,
`build/anysonar-isolated-tls` and `build/anysonar-isolated-pages`.
The final ARM64 release compilation also passed. The host regression run passed
172 tests across 23 suites. Artifact hashes are recorded in the manifest above.
The independent aggregate workspace linker blocker is tracked in
[issue #1427](https://github.com/brianmayclone/anyos/issues/1427).

### File and storage protocol capabilities

| Protocol | Search and selected endpoint | Runtime limits |
| --- | --- | --- |
| FTP | Greeting/feature discovery; selected login, EPSV and MLSD directory list | No filesystem mount or file transfer action; plain FTP remains unencrypted |
| FTPS | Advertised explicit TLS on port 21, implicit TLS on 990; verified control/data TLS for selected listing | Requires trusted chain, hostname/IP and valid system time; EPSV and MLSD required |
| WebDAV(S) | OPTIONS capability search on 80/443; selected Depth-1 PROPFIND directory listing | Basic credentials over verified HTTPS only; bounded Content-Length/chunked replies; no redirect following or filesystem mount |
| SSH/SFTP | SSH banner evidence is shown as SFTP unconfirmed | No maintained SFTP client yet; SSH reachability does not confirm SFTP |
| iSCSI | Discovery login, SendTargets target names; selected endpoint can be queried again on its supplied port | Normal-session LUN mounts; no CHAP; see network block guide |
| NVMe/TCP | IC handshake, Discovery Controller Connect and Discovery Log; ports 8009 and 4420, or selected custom port | No digests/TLS, CPDA zero, TCP/IPv4 records, at most 64 entries; 512-byte namespace mounts; see network block guide |

Storage discovery runs read-only and does not format, partition or mount a disk.
The kernel supports iSCSI and NVMe/TCP block mounts through shell and anySonar.
Use Verbinden to attach or Target prüfen for discovery. See the
[network block guide](network-block-storage.md) for options and limits. The generic discovery-service URI is retained when a server confirms
the protocol but refuses anonymous target listing. Each socket session has a
10-second cumulative budget in addition to per-I/O limits. Fabrics RDMA and
Fibre Channel transports require separate hardware and initiator support.

The extension is tracked in [issue #1472](https://github.com/brianmayclone/anyos/issues/1472).
Missing SFTP integration is tracked in [#1480](https://github.com/brianmayclone/anyos/issues/1480)
and attachable block initiators in [#1481](https://github.com/brianmayclone/anyos/issues/1481).

Selected file results preserve their source protocol/authority; cross-host WebDAV
hrefs are ignored. FTP child names are URI-encoded and decoded only for validated
FTP path commands. Directory inspection uses **Dienst prüfen** and does not
create a filesystem mount. Password remembering also applies to FTP, explicit/implicit
FTPS and WebDAVS directory inspection: successful listings save an explicitly entered, nonempty secret in the
application keyring when enabled; an empty password field reloads it for the same
protocol, server, port and account, including while browsing child directories.
Failed listings do not save credentials; keyring failures are shown in the status.
Login mount automation remains SMB-only. Plain WebDAV rejects credentials.
No range operation transmits entered credentials. TLS file-client transport uses
the shared diagnostic callback registry, independent handles and a 15-second
budget; failed verification leaves the stream unusable.

Protocol verification outputs and the tested release bundle are in
`build/anysonar-protocols`. Thirty-one host checks cover target expansion, SMB/NFS
rules, file protocol parsing, HTTP framing, XML entities, child URLs and storage
log parsing. The native fixture validates FTP and FTPS directory lists, WebDAV
and WebDAVS chunked XML responses, iSCSI SendTargets and NVMe/TCP Discovery Log.
Physical storage target interoperability and ARM hardware runtime remain separate.

The final protocol-extension bundle is `build/anysonar-protocols/release.app`.
Its executable matches `release.bin`; hashes are in `artifacts.json`. The exact
release passed native protocol acceptance, wrong-host credential suppression
and SMB/NFS range-discovery regression. Both target builds passed.
