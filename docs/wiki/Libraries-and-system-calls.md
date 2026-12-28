# Libraries and system calls

## Most programs need only these

| Library | For |
| --- | --- |
| [anyos_std](../stdlib-api.md) | Files, processes, network, text, time |
| [libanyui](../libanyui/anyui-api.md) | Windows and controls |

## More libraries

| Topic | Library |
| --- | --- |
| Opening documents | [libopen and file associations](../file-types.md) · [Declare file types in Info.conf](../file-types.md#what-a-program-can-open) |
| Pictures and drawing | [libimage](../libimage-api.md) · [libsvg](../libsvg-api.md) · [librender](../librender-api.md) · [libfont](../libfont-api.md) · [libpdf](../libpdf-api.md) |
| 3D | [libgl](../libgl-api.md) · [Graphics interface](../graphics-api.md) |
| Data | [libdb](../libdb-api.md) · [libini](../libini-api.md) · [libzip](../libzip-api.md) |
| Web | [libwebview](../libwebview-api.md) · [libjs](../libjs-api.md) |
| Sound and video | [Recording](../capture.md) · [libsynth](../libsynth-api.md) · [Video formats](../video-codecs.md) |
| Secure connections | [Certificates](../certificates.md) · [Keyring](../keyring.md) |
| Windows without libanyui | [libcompositor](../libcompositor-api.md) |
| C and C++ | [C library](../libc/libc-api.md) · [C++ library](../libc/libcxx-api.md) |

The list of all libraries is the folder [`libs`](../../libs).

## System calls

Programs should use `anyos_std`. It calls the kernel for you, and system calls can still
change. If you work on the library or the kernel, see the
[system call reference](../syscalls.md).

## Something is missing?

Look in [`libs`](../../libs) first. What several programs can use belongs into a shared
library, not into one program.
