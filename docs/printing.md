# Native printing

The system service `spoold` holds PDF jobs in memory. Start by staging a document.
The returned ID belongs to your user account.

```sh
print submit /sample.pdf
print list
```

Use `print cancel ID` to discard the local job. Use `print release ID` only when
you intend to send the held document to the configured printer. A missing
printer leaves the document held. A sending job cannot be cancelled. Removing
an accepted result only clears its local history.

| State | Meaning |
| --- | --- |
| Receiving | The owner is transferring the PDF to the local service. |
| Held | The service received all bytes and checked the PDF header and end marker. |
| Queued | The owner requested delivery. Jobs run in release order. |
| Sending | The IPP worker is submitting the document. |
| Accepted | The endpoint returned IPP success, the matching request ID and a positive job ID. Paper output is unconfirmed. |
| Failed | Delivery could not be confirmed. Check the printer before submitting again to avoid duplicate pages. |

## Administrator configuration

The default configuration has no output endpoint. On an isolated, trusted
network an administrator can set `services/spoold/config/args` in the
system registry to `--ipp ipp://192.0.2.10:631/ipp/print`, replacing the
documentation address with a PDF-capable printer, then restart the service.
The first backend implements the [IPP/1.1 Print-Job operation](https://www.rfc-editor.org/rfc/rfc8010#appendix-A.1)
over unencrypted HTTP to a fixed numeric IPv4 address. It requires a response
with Content-Length. IPPS, authentication, discovery, redirects and printer-side
cancellation are unsupported. Avoid confidential documents on this transport.
No remote listener is opened by the spooler.

Jobs disappear when the service stops. Incomplete uploads expire after
one minute, held documents after 15 minutes and finished records after
one minute. The queue allows eight jobs and 16 MiB per UID, with a global
limit of 32 jobs and 32 MiB. Each PDF is limited to 8 MiB. The service
does not render files and never opens a client-supplied path.

## Application integration

Declare `print` in the application's Info.conf capabilities. The kernel
requires the print capability for syscall 718 and attaches the sender's UID.
Only the root-owned service process running the protected spooler image
can receive and reply to those requests. Jobs are shared between permitted
applications of the same UID.

Use `anyos_std::printing::submit_pdf(bytes)`, `jobs()`, `cancel(id)` and
`release(id)` from a worker thread. These calls wait for local replies.
The final two operations are distinct so applications can offer confirmation
before delivery. Native adapter integration is available. The AXE, LXE and
WXE printing frontends are pending.

## Verification

Run `tests/printing/check.sh` from the repository with a Rust toolchain.
Its seven tests use a synthetic scheduler and in-memory jobs. For a guest
test, boot a private overlay, leave the endpoint unset, submit a synthetic
PDF as a standard user and inspect the queue. Release should report a
missing printer, preserving the job until cancelled. To test delivery
without physical output, configure a dedicated local test sink in a private
guest. Verify the complete PDF body and return an IPP success response with
the received request ID and a positive job ID before checking for Accepted.
