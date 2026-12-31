# Microsoft Store catalog and WinGet selection

Use this library from a background worker. The caller owns the online search
setting and submits a query only when the user explicitly searches. Never send
incremental keystrokes or a list of installed programs. Use `bundled()` for local
search even when online search fails.

- `search(query, market, wanted)` sends a JSON keyword and a two-letter market to
  [Microsoft's catalog](https://storeedgefd.dsx.mp.microsoft.com/v9.0/information).
  It requests up to five IDs, looks up the current version of each product and
  lists classic installers first. The search budget is 25 seconds. Blocking
  system operations such as DNS can return after that budget. If the user
  changes the query, return false from `wanted` and discard obsolete results.
- `product(id, market, wanted)` reads a bundled ID containing a dot locally.
  IDs starting with XP or 9 and containing no dot use Microsoft's service.
  The process keeps up to 24 validated product records by market and ID for
  five minutes. It does not persist search terms or cache executable files.
- Keep the original source, product ID, publisher, version and selected installer
  together. Never merge by title alone. Only free products with the required
  terms qualify. Show the terms before installation. A product without an
  installer cannot be installed by this library. This includes Store-only apps.
- `installer.registration` describes the expected Windows uninstall record
  for the selected installer. Use its name, version, publisher and product code
  together. They may differ from the catalog metadata. Missing, incomplete
  or multiple records provide no additional evidence for matching an installation.
- `download(installer, path, progress)` expects a new absolute file name in a
  private directory. Use an MSI suffix for MSI packages and EXE otherwise.
  An extensionless Microsoft CDN URL must match a supported cache path
  under `cdn.storeedgefd.dsx.mp.microsoft.com/eus2/cachedpackages/`
  and contain the full catalog SHA-256 as its cache key. During readback,
  these downloads also require the DOS executable or compound document
  signature for the stated installer type. The header alone cannot confirm
  a valid PE or Windows Installer database.
  The two progress values are the received and expected byte counts. Zero for
  the expected count means the length is unknown. A full progress bar does
  not signal that the file is ready.
- Installer downloads start with a five-minute budget. Each 64 bytes accepted
  by the file writer adds one millisecond, up to just under 75 minutes
  for 256 MiB or more. Headers, redirect responses and advertised sizes do not earn
  extra time. The 20-second receive idle timeout remains in force. Search
  and product lookups retain their own fixed deadlines.
- Only a successful return permits handoff. The library writes at most 512 MiB,
  synchronizes and closes the temporary file, and reads all bytes back through
  EOF to verify the length and SHA-256 digest. It publishes the verified file
  without replacing an existing target. The caller keeps it private through
  process exit and removes it afterwards. A matching digest verifies the bytes
  against the catalog. It does not grant administrator privileges or accept
  an application's license.

See the [WinGet snapshot](winget/README.md) for attribution and the metadata
verification command. The catalog and download tests use the `host` feature.
With the Store dependency integrated, run
`cargo +stable test -p libmsstore --lib --features host --target x86_64-unknown-linux-gnu`
from the workspace. The separate `installation` feature requires the Windows
installation module.
