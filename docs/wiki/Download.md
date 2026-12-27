# Download

> **Stable or Testing?** The latest release is the stable one, and the right choice for
> nearly everyone. Releases marked *Pre-release* with *Testing* in the title are early
> versions to try a correction or new hardware support. Use them on a computer without
> important data. [More about the difference](../releases.md#stable-and-testing)

1. Open the [latest release](https://github.com/brianmayclone/anyos/releases/latest).
2. Download **anyos-x86_64.iso**. This is the installer.
3. Read *Known issues* on the same page.

The other files there belong to the update function. You do not need them.

## Check the download

This finds a damaged file. The right value is in **SHA256SUMS** on the release page.

| System | Command |
| --- | --- |
| Windows (PowerShell) | `Get-FileHash anyos-x86_64.iso` |
| macOS | `shasum -a 256 anyos-x86_64.iso` |
| Linux | `sha256sum anyos-x86_64.iso` |

## What next?

- **Virtual machine:** attach the ISO file as a disc and go on with
  [Install anyOS](Install-anyOS.md).
- **Real computer:** [prepare a USB drive](Prepare-a-USB-drive.md).
