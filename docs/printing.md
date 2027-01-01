# Printing in anyOS

## Choose a printer

Open **Settings → Devices → Printers** from an administrator account.
**Nearby printers** starts a short search when the Devices page opens.
Click **Refresh** to repeat it. Select a printer and check the address.
For IPP, the selection fills in the queue and preselects **IPP · Automatic**.
For JetDirect, choose the printer's PostScript or PCL 5 driver explicitly.
Only **Apply** changes the system default.

To configure a network printer manually, choose **IPP · Automatic**, enter its DNS name
or IPv4 address and click **Apply**. The system asks the selected printer
for its supported formats without sending a document. It selects PDF when
available, otherwise PostScript. If the printer reports neither format or
the query fails, the previous default stays in place. Choose a specific
driver manually to override this preference. An IPP printer using PCL 5
must be reachable during setup.

The system keeps one default printer across restarts. Choosing **None**
disables delivery.
Configuration changes wait until there are no queued or sending jobs.

| Driver | Address in Settings | Input |
| --- | --- | --- |
| IPP · PDF | DNS name or IPv4 address, optionally with port and queue path | Printer-ready PDF |
| IPP · PostScript or PCL 5 | DNS name or IPv4 address, optionally with port and queue path | Plain text |
| JetDirect · PostScript or PCL 5 | Numeric IPv4 address, optionally with port | Plain text |
| USB · PostScript or PCL 5 | Connect the printer and select its vendor and product ID | Plain text |

IPP defaults to port 631 and path `/ipp/print`. For example, enter
`printer.example.org` or `printer.example.org:8631/printers/laser`.
The spooler resolves hostnames through anyOS at delivery time. The
automatic option uses IPP Get-Printer-Attributes on the specified queue.
JetDirect defaults to
port 9100. Check the printer's manual for the correct language and queue.
Use a trusted network. Both network transports send documents in clear text.
IPPS, authentication, redirects and printer-side cancellation
are unavailable. The [IPP/1.1 Print-Job operation](https://www.rfc-editor.org/rfc/rfc8010#appendix-A.1)
requires a response with Content-Length. The service opens no inbound port.

### Nearby printers

The search sends two rounds of IPv4 multicast requests over about 2.5
seconds. It uses [one-shot mDNS](https://www.rfc-editor.org/rfc/rfc6762#section-5.1)
for Bonjour DNS-SD services `_ipp`, `_ipps`, `_pdl-datastream` and
`_printer` under `_tcp.local`. It also sends a WS-Discovery 2005/04
PrintDevice probe. There are no port scans or background searches after
this interval. Multicast must be available on the local network.

The results combine announcements from the same local IPv4 address.
The address comes from the response source. The browser ignores remote
metadata URLs and does not resolve advertised names. An IPP result needs
both a service port and a valid `rp` queue path. WSD, IPPS and LPD are
discovery-only. A secure announcement prevents automatic use of any
plaintext endpoint at that address. When several different queues share
an address, enter the desired queue manually. Discovery is unauthenticated.
Check the printer's identity before applying settings.

### USB printers

USB enumeration on x86-64 covers printer class 7, subclass 1, protocols 1
and 2 with a bulk OUT endpoint on the default interface setting. Reopen
the page after connecting a printer. Two connected printers with the same
vendor and product IDs cannot be addressed separately. Disconnect one to
continue. Check the manual for PostScript or PCL 5 support before selecting
a USB or JetDirect driver. IPP-over-USB, vendor raster protocols and
PCL XL require other drivers.

### Use a PCL 5 printer

Select **PCL 5** explicitly when the printer manual confirms this language.
Automatic detection never assumes PCL 5 support. For IPP, the printer must
also advertise [application/vnd.hp-PCL](https://www.iana.org/assignments/media-types/application/vnd.hp-PCL).
That format alone does not identify a PCL version. If the printer reports
only PCL XL or raw binary data, setup fails. The spooler repeats the
check at the resolved address for each IPP job. If it fails, the job is
marked Failed before any document bytes leave the spooler.

### Command line

Administrators can also run one of these commands with their own address.
The documentation addresses are examples. Use `probe` to check PDF,
PostScript and PCL support without saving. Use `auto` to query and save.

```sh
print probe ipp://printer.example.org/ipp/print
print auto ipp://printer.example.org/ipp/print
print setup ipp://192.0.2.10:631/ipp/print
print setup ps+ipp://192.0.2.11/ipp/print
print setup socket://192.0.2.12:9100
print setup pcl5+ipp://printer.example.org/ipp/print
print setup pcl5+socket://192.0.2.13:9100
print usb
print setup usb://1234:abcd
print setup pcl5+usb://1234:abcd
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

## Print from an app

Notepad and Image Viewer have **File → Print…**, also with Ctrl+P. Choose pages,
copies and paper, then **Print**, or **Save as PDF…** for a file. The printer must
take PDF; with another driver only the file is available. The first start of an
app asks for permission to print; change it later in **Settings → Apps**. Notepad prints what the
window shows, saved or not. Letters are drawn as shapes, so text in these PDF
files cannot be selected or searched. Emoji are missing. At most 500 pages can be
printed at once; choose a range for longer texts.

### Print from a program

`libs/libprint` shows the common dialog, delivers the file from a thread of its own
and tells the user how it went.

```rust
libprint::print(Some(&win), "Notes.txt", |options| {
    libprint::text("Notes.txt", &text, 4, options)   // or libprint::picture, libprint::formatted for a RichTextEditor, or an own PDF
});
```

The app needs `print` and `thread` in the `capabilities` of its `Info.conf`.
`make` returns the PDF file, or nothing if the chosen range has no page. A program
that ends right after printing calls `libprint::tend` until it returns `false`.

`libprint::print_from` also takes the folder of the document, where the dialog for a
PDF file then begins.

## Formats and limits

The PDF driver forwards up to 8 MiB after checking the header and end
marker. Both text drivers accept UTF-8 text with printable Latin-1
characters, tabs and line breaks. PostScript uses Courier with 80 columns
and 60 lines per page. The [PCL 5 driver](https://www.hp.com/ctg/Manual/bpl13205.pdf)
selects ISO Latin-1, fixed-pitch Courier and six lines per inch. It wraps at
76 columns and starts a new page after 58 lines, keeping the printer’s
paper size. Use A4 or Letter. Text input is limited to 256 KiB. Documents
over 100 generated pages fail before transmission. The spooler rejects
embedded printer control characters. PDF conversion and arbitrary
PostScript or PCL submission are unavailable.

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

Programs with windows use `PrintDialog` of libanyui: it asks for pages, copies
and paper and offers a PDF file instead of the printer. `PrintDialog::page_setup`
asks for the paper alone. macOS programs (MXE) draw their pages into a PDF file.
The `mxe` command passes it on only after a click on **Print** in this dialog,
also if the program wants to print without asking.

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
the host. It prints a random loopback port and six queue paths. Use a
disposable QEMU guest with user networking and access to host loopback.
In the following commands replace PORT with the printed number.

```sh
print probe ipp://10.0.2.2:PORT/pdf
print auto ipp://10.0.2.2:PORT/ps
print printer
print auto ipp://10.0.2.2:PORT/both
print auto ipp://10.0.2.2:PORT/raster
print printer
print setup pcl5+ipp://10.0.2.2:PORT/pcl
print setup pcl5+ipp://10.0.2.2:PORT/pclxl
print printer
```

The first saved queue should use PostScript. The dual-format queue should
select PDF. The raster-only queue should fail and leave the dual-format
queue selected. Explicit PCL 5 setup should accept `/pcl` and reject
`/pclxl` while keeping `/pcl` selected. The fixture discards documents. Stop it with Ctrl+C.
