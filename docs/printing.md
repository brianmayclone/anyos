# Printing in anyOS

## Choose a printer

Open **Settings → Devices → Printers** from an administrator account.
For a network printer, choose **IPP · Automatic**, enter its DNS name
or IPv4 address and click **Apply**. The system asks the selected printer
for its supported formats without sending a document. It selects PDF when
available, otherwise PostScript. If the printer reports neither format or
the query fails, the previous default stays in place. Choose a specific
driver manually to override this preference or configure an offline printer.

The system keeps one default printer across restarts. Choosing **None**
disables delivery.
Configuration changes wait until there are no queued or sending jobs.

| Driver | Address in Settings | Input |
| --- | --- | --- |
| IPP · PDF | DNS name or IPv4 address, optionally with port and queue path | Printer-ready PDF |
| IPP · PostScript | DNS name or IPv4 address, optionally with port and queue path | Plain text |
| JetDirect · PostScript | Numeric IPv4 address, optionally with port | Plain text |
| USB · PostScript | Connect the printer and select its vendor and product ID | Plain text |

IPP defaults to port 631 and path `/ipp/print`. For example, enter
`printer.example.org` or `printer.example.org:8631/printers/laser`.
The spooler resolves hostnames through anyOS at delivery time. The
automatic option uses IPP Get-Printer-Attributes on the specified queue.
Network browsing and multicast DNS are unavailable. JetDirect defaults to
port 9100. Check the printer's manual for the correct language and queue.
Use a trusted network. Both network transports send documents in clear text.
IPPS, authentication, redirects and printer-side cancellation
are unavailable. The [IPP/1.1 Print-Job operation](https://www.rfc-editor.org/rfc/rfc8010#appendix-A.1)
requires a response with Content-Length. The service opens no inbound port.

USB enumeration on x86-64 covers printer class 7, subclass 1, protocols 1
and 2 with a bulk OUT endpoint on the default interface setting. Reopen
the page after connecting a printer. Two connected printers with the same
vendor and product IDs cannot be addressed separately. Disconnect one to
continue. A listed USB interface does not guarantee PostScript support.
IPP-over-USB, vendor raster protocols and PCL require other drivers.

Administrators can also run one of these commands with their own address.
The documentation addresses are examples. Use `probe` to check PDF and
PostScript support without saving. Use `auto` to query and save.

```sh
print probe ipp://printer.example.org/ipp/print
print auto ipp://printer.example.org/ipp/print
print setup ipp://192.0.2.10:631/ipp/print
print setup ps+ipp://192.0.2.11/ipp/print
print setup socket://192.0.2.12:9100
print usb
print setup usb://1234:abcd
print setup off
```

The service saves the URI in `/System/etc/printer.conf`. A legacy
`--ipp ipp://…` argument in `services/spoold/config/args` overrides that
file and locks configuration until removed and the service restarted.
Use `print printer` to see the active URI.

## Send a document

Submit the file matching your driver. The central service holds each job
until you explicitly release it.

```sh
print submit /sample.pdf
print text /sample.txt
print list
```

Check the destination with `print printer`. Run `print release ID` with
the returned job number to send a document. A missing or incompatible
driver leaves the job held. Use `print cancel ID` to discard a local job
or remove a finished record. A sending job cannot be cancelled.

| State | Meaning |
| --- | --- |
| Receiving | The owner is transferring the document to the local service. |
| Held | The service received all bytes and checked the format. |
| Queued | The owner requested delivery. Jobs run in release order. |
| Sending | The worker is preparing and transferring the document. |
| Sent | The USB or JetDirect transport accepted the bytes. |
| Accepted | The IPP endpoint returned success with a matching request ID and a positive job ID. |
| Failed | Delivery could not be confirmed. Check the printer before resubmitting to avoid duplicate pages. |

Neither Sent nor Accepted confirms physical output. The spooler never
retries automatically.

## Formats and limits

The PDF driver forwards up to 8 MiB after checking the header and end
marker. The PostScript driver creates pages from UTF-8 text with printable
Latin-1 characters, tabs and line breaks. It uses Courier, wraps at 80
columns and fits 60 lines per page. Input is limited to 256 KiB. Documents
over 100 generated pages fail before transmission. PDF conversion and
arbitrary PostScript submission are unavailable.

Jobs disappear when `spoold` stops. Incomplete uploads expire after
one minute, held documents after 15 minutes and finished records after
one minute. The queue allows eight jobs and 16 MiB per UID, with a global
limit of 32 jobs and 32 MiB.

## Application integration

Declare `print` in the application's Info.conf capabilities. The kernel
requires this capability for syscall 718 and attaches the sender's UID.
Only the root-owned protected spooler can receive and answer requests
and transfer bytes through the USB printer interface. Jobs are shared
between permitted applications of the same UID. The service receives bytes
and never opens a client-supplied path.

Use `anyos_std::printing` from a worker thread. Call `printer()`,
`submit_pdf(bytes)` or `submit_text(text)`, `jobs()`, `cancel(id)` and
`release(id)` as needed. These calls wait for local replies. Native clients
can integrate the API directly. AXE, LXE and WXE frontends are pending.

## Verification

Run `tests/printing/check.sh` with a Rust toolchain. The offline suite
uses synthetic hostname lookups, IPP format responses, scheduler
identities, USB descriptors, a simulated bulk
transfer and in-memory jobs. It also checks generated PostScript with
Ghostscript when available.

For guest tests use a private overlay and local test receivers. Submit a
synthetic text file to a TCP receiver, release it and verify the resulting
PostScript and Sent status. Then select an IPP test receiver and release a
synthetic PDF. Verify the complete PDF body and return an IPP success
response with the received request ID and a positive job ID before checking
for Accepted. These tests require no physical output.

For a local IPP fixture, start `python3 tests/printing/ipp_sink.py` on
the host. It prints a random loopback port and four queue paths. Use a
disposable QEMU guest with user networking and access to host loopback.
In the following commands replace PORT with the printed number.

```sh
print probe ipp://10.0.2.2:PORT/pdf
print auto ipp://10.0.2.2:PORT/ps
print printer
print auto ipp://10.0.2.2:PORT/both
print auto ipp://10.0.2.2:PORT/raster
print printer
```

The first saved queue should use PostScript. The dual-format queue should
select PDF. The raster-only queue should fail and leave the dual-format
queue selected. The fixture discards documents. Stop it with Ctrl+C.
