# Microsoft Office on WXE

**Installation is blocked.** The current WXE runtime can inspect PE32
images and execute selected x64 PE32+ programs. Microsoft ships 32-bit
bootstrap programs even for the 64-bit Office suite. Selecting
`OfficeClientEdition="64"` changes the requested application architecture.
WXE must still start the installer before it can read that setting.

## What ran in anyOS

The test used the [Microsoft Office Deployment Tool](https://www.microsoft.com/en-us/download/details.aspx?id=49117)
16.0.20527.20150 and the English Microsoft 365 Apps retail medium
16.0.17928.20148. A fresh x86-64 anyOS guest booted from a private UEFI disk
with external networking disabled. Each test used the built-in WXE loader.

| Component | PE architecture | Result |
| --- | --- | --- |
| ODT self-extractor | i386 | WXE rejected launch with status 1 |
| Extracted ODT `setup.exe /configure odt.xml` | i386 | Rejected before configuration with status 1 |
| Retail `Office/Setup64.exe` | i386 | Rejected before startup with status 1 |
| `OfficeC2RClient.exe` from `i640.cab` | AMD64 | Reached clipboard format registration, then faulted during startup with exit 139 |
| `OfficeClickToRun.exe` and `IntegratedOffice.exe` from the same cabinet | AMD64 | Entered user code and exited with 139 |

The last three checks launched the components individually to find runtime
gaps. They do not verify deployment, service installation, activation, Word
or Excel. On the client path the last unresolved import observed before
the fault was `VCRUNTIME140.dll!__std_type_info_name`. COM, Windows
resources and other CRT calls were also unresolved. Track this work in
[Office installation #38](https://github.com/brianmayclone/anyos/issues/38)
and [native PE32 execution #41](https://github.com/brianmayclone/anyos/issues/41).

## Reproduce the offline check

Build an x86-64 anyOS image and install the host tools described in the
[compatibility guide](../../tests/compat/README.md), including KVM,
OVMF and `cabextract`. Supply original Microsoft media you are authorized
to use. Keep the files and logs private. The runner verifies SHA-256
hashes before extracting the cabinets, prepares a temporary disk and
removes it after the run. Use a new output directory for each run.

```sh
python3 tests/compat/windows_office.py \
  --odt /path/to/officedeploymenttool_20527-20150.exe \
  --output build/office-check
```

For the optional retail checks, add one or both of the following options
using files from Microsoft 365 `O365ProPlusRetail.img` (en-US).

```text
--setup64 /path/to/Office/Setup64.exe
--i640 /path/to/Office/Data/16.0.17928.20148/i640.cab
```

The [ODT configuration mode](https://learn.microsoft.com/en-us/microsoft-365-apps/deploy/overview-office-deployment-tool)
uses a local XML file with a visible UI and automatic license acceptance
disabled. The runner supplies no account, license key or Office content
stream. It reports launcher errors and Windows process exit codes
separately, and exits nonzero when a check fails. The current result is 1.
Only private staging and serial logs remain in the output directory.

## Native runtime coverage

The standard `hello.exe` probe exercises these functions without Microsoft
software, including failure paths. They are shared by all WXE applications.

- UTF-16 ordinal comparisons support counted strings and single-unit
  uppercase mapping. `CompareStringEx` supports a limited default,
  invariant and en-US comparison. Full linguistic collation is pending.
- The runtime handles WinMain argument tails, initial wide environment
  access, bounded string copies and decimal conversion with range errors.
- `LoadLibraryExA` supports the existing WXE search path and System32
  lookup. Unsupported data-file and resource mappings fail explicitly.
- `InitOnceBeginInitialize` and `InitOnceComplete` share atomic process
  state, permit retries after failure and publish an aligned context.
- Registered clipboard format names are scoped by anyOS UID until reboot.
  The catalog stores up to 512 names per user and 4096 overall. Each name
  is limited to 255 UTF-16 units. Clipboard data transfer remains separate.
