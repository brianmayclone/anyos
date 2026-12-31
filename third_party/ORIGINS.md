# Third-Party Source Origins

These libraries are vendored directly into the repository.
Below are the upstream URLs and the commit hashes they were pinned to.

| Directory | Upstream | Commit |
|-----------|----------|--------|
| bearssl | https://www.bearssl.org/git/BearSSL | `3d9be2f60b7764e46836514bcd6e453abdfa864a` |
| minimp3 (CC0) | https://github.com/lieff/minimp3 | `0dd168c43a4168a5954a8931d0c60f41ddf25322` |
| wpa_core 33.0.0 (BSD-2-Clause) | https://crates.io/crates/wpa_core | One local change, see its [UPSTREAM.md](wpa_core/UPSTREAM.md) |
| mimalloc 2.2.4 (MIT; only `src` and `include`, without the parts for other systems; `MI_NO_PRCTL` added in `src/prim/unix/prim.c`) | https://github.com/microsoft/mimalloc | tag `v2.2.4` |
| tabler-icons 3.37.1 (MIT; only the licence is here, the drawings are packed in `sysroot/System/media/ico.pak`, see `tools/symbols.py`) | https://registry.npmjs.org/@tabler/icons/-/icons-3.37.1.tgz | SHA-256 `0f6c6b2c2c0ba675352f6eb2ba1980d4c642db37983ce0f7a2eb75d6c98a23f1` |
| quake | https://github.com/id-Software/Quake | `bf4ac424ce754894ac8f1dae6a3981954bc9852d` |

## NVIDIA kernel driver

[`scripts/build_nvidia_module.sh`](../scripts/build_nvidia_module.sh)
downloads the source of the
[NVIDIA open GPU kernel modules 595.112.07](https://github.com/NVIDIA/open-gpu-kernel-modules/tree/595.112.07)
and checks its SHA-256 sum. Only `src/nvidia`, `src/nvidia-modeset` and
`src/common` are compiled, unmodified and under the MIT license. The Linux
kernel files in `kernel-open` are not used. The GSP firmware has its own
license, is not downloaded and is not part of the image.

## Linux graphics drivers

[`scripts/build_drm_module.py`](../scripts/build_drm_module.py) downloads two
sources at a fixed commit and compiles parts of them into one module:

| Source | Commit | Used parts |
|--------|--------|------------|
| [FreeBSD drm-kmod](https://github.com/freebsd/drm-kmod), the graphics code of Linux 6.14 | `a6dd136bda189c218af82fb446a7f3f7b1ae32ab` | `amdgpu`, `i915`, DRM core, TTM (mostly MIT) |
| [FreeBSD](https://github.com/freebsd/freebsd-src) | `d87a78f451fbcda85ba97cbf7622ac4568da8055` | linuxkpi, task queues, string functions (mostly BSD) |
| [Linux 6.14](https://github.com/torvalds/linux), only for `--driver nouveau` | `38fec10eb60d687e30c8c6b5420d86e8149f7557` | `drivers/gpu/drm/nouveau` (MIT) |

Ten files that are only available under the GPL, or whose licence is
open, are deleted after the download. `drivers/gpu/linux` and `drivers/gpu/amd/linux` replace what is
needed of them. The script
stops if a file under the GPL alone gets into the module, and lists files
without a licence text in `build/amdgpu/without-licence.txt`. For `i915` they
belong to FreeBSD, under its general BSD licence, or are generated. The one
exception, `include/drm/drm_device.h`, was split from `include/drm/drmP.h`, which
carries the MIT text in Linux 4.12. The notices of all files are written to
`i915.licences.txt` and have to accompany the module, also in an image. In
`amdgpu` one file is open: AMD's register list `dcn_4_1_0_sh_mask.h` for the display of
RDNA 4 names no licence, also in Linux itself (checked on 24 December 2026, none of its four
commits says anything about one). All other register lists of AMD there are under the MIT licence,
also the one with the matching addresses, so this looks like an oversight. Linux's rules put a
file without a notice under the licence of the whole, GPL-2.0. The project owner decided on
24 December 2026 to include the driver for now, with this point open. `-DANYOS_AMDGPU=OFF` builds
an image without the driver and its firmware.

For `nouveau`, `drivers/gpu/nvidia/linux` holds what FreeBSD's layer lacks. Its headers
have the names of those in Linux, but were written for anyOS and contain nothing of them.
54 headers of nouveau itself name no licence, while the files that use them are under the MIT
licence. This looks like an oversight, but is open for 53 of them: Linux's rules put a file
without a notice under the licence of the whole, GPL-2.0. The one exception, `rpc_global_enums.h`, comes from
NVIDIA's open kernel modules, which are under the MIT licence. The project owner decided on
28 December 2026 to include the module in releases with this point open, switched off. Nothing loads it
and the start menu does not offer it, as it has not run on a real card yet. An image without
`nouveau.mod` in `ANYOS_DRIVER_MODULES` does not have it. The notices of all files are in
`nouveau.licences.txt` beside it. Its firmware is not part of any image and only fetched
for tests, by [`tests/lab/nvidia_firmware.py`](../tests/lab/nvidia_firmware.py): unchanged from
linux-firmware 20250917, with `LICENCE.nvidia` beside it.

The image build adds AMD's firmware unchanged from linux-firmware 20250917. The
[manifest](../drivers/gpu/amd/linux/firmware.sha256) holds the checksum of each file.
`LICENSE.amdgpu` permits copies in binary form together with its text, which lies beside the files
in `/System/Drivers/firmware/amdgpu`.

An image with `i915.mod` also has `i915/kbl_dmc_ver1_04.bin` from there, commit
`add225168d0d1ba4c174d5eb15272b53de01ad5a`, for the power saving of Kaby Lake, Coffee Lake and
Comet Lake ([checksums](../drivers/gpu/intel/linux/firmware.sha256)). `LICENSE.i915` permits copies
in binary form without changes together with its text. The text and the origin lie beside the file in
`/System/Drivers/firmware/i915`, the text also in `/System/share/licenses/i915-firmware`.

## Fonts

The fonts in `sysroot/System/fonts` are unmodified release files under the
SIL Open Font License 1.1, DejaVu Sans under the free licences of Bitstream
Vera and Arev. Their licence texts lie in the same directory and
are part of the image.

| File | Upstream file |
|------|---------------|
| `inter-*.ttf` | `extras/ttf/Inter-*.ttf` of [Inter 4.1](https://github.com/rsms/inter/releases/tag/v4.1) |
| `jetbrains-mono.ttf` | `fonts/ttf/JetBrainsMonoNL-Regular.ttf` of [JetBrains Mono 2.304](https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304) |
| `NotoColorEmoji.ttf` | [Noto Emoji](https://github.com/googlefonts/noto-emoji) |
| `dejavu-sans.ttf` | `ttf/DejaVuSans.ttf` of [DejaVu 2.37](https://github.com/dejavu-fonts/dejavu-fonts/releases/tag/version_2_37) |
| `eb-garamond.ttf` | `ofl/ebgaramond/EBGaramond[wght].ttf` of [Google Fonts](https://github.com/google/fonts/tree/main/ofl/ebgaramond), SIL Open Font License 1.1 |

## Intel wireless firmware

The four `iwlwifi-*.ucode` files in `sysroot/System/Drivers/wifi` match
[linux-firmware 20250917](https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/refs/tags/20250917/intel/iwlwifi/)
byte for byte. The image includes the [Intel binary redistribution notice](../sysroot/System/Drivers/wifi/LICENCE.iwlwifi_firmware.txt)
alongside them. [SHA-256 checksums](../drivers/network/wifi.sha256) cover
these files and both firmware license texts. The same
[release manifest](https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/refs/tags/20250917/WHENCE)
lists the AX210 and AX211 platform NVM files under the Intel notice.
The build also fetches the AX201 and AC 9560 microcode for the QuZ, Qu and SO chipsets from the same release.
It verifies the [microcode checksum](../drivers/network/iwl_wifi/ucode.sha256)
and includes the unchanged binary alongside the Intel license.
The image build downloads both NVM files unchanged and verifies the
[platform NVM checksums](../drivers/network/iwl_wifi/pnvm.sha256).

## RTL8852B register tables

`kernel/src/drivers/network/rtw89/rf_tables.rs` contains converted register
tables from [Linux v6.8 `rtw8852b_table.c`](https://github.com/torvalds/linux/blob/v6.8/drivers/net/wireless/realtek/rtw89/rtw8852b_table.c).
The Realtek BSD-3-Clause copyright notice and license conditions are retained
in that source file. The tables contain no firmware binary.

The image build downloads `System/Drivers/wifi/rtw8852b_fw-1.bin` from the
unmodified [linux-firmware 20250917 release](https://kernel.googlesource.com/pub/scm/linux/kernel/git/firmware/linux-firmware/+/refs/tags/20250917/rtw89/rtw8852b_fw-1.bin)
(SHA-256 `95076d6d128695b29830e8a0e5efbd0af60a5590ad37bbd8591a0281952a61de`).
Its redistributable binary license is included as
`sysroot/System/Drivers/wifi/LICENCE.rtlwifi_firmware.txt`.

## rtw89

`rtw89` holds files of the Realtek driver from
[Linux v6.12](https://github.com/torvalds/linux/tree/v6.12/drivers/net/wireless/realtek/rtw89).
Every file carries `GPL-2.0 OR BSD-3-Clause`. anyOS uses them under the
[BSD-3-Clause terms](rtw89/LICENSE). Two places are changed and marked with
"anyOS:" in the source: the card address falls back to the card memory, and
beacons report their signal level. `acpi.c` is left out.

The image build downloads `rtw8922a_fw-1.bin`, `rtw8852c_fw-1.bin`,
`rtw8852a_fw.bin`, `rtw8852bt_fw.bin` and `rtw8851b_fw.bin` from the linux-firmware release
above and verifies their [checksums](../drivers/network/wlan/firmware.sha256).

## rtw88

`rtw88` holds files of the older Realtek driver from
[Linux v6.12](https://github.com/torvalds/linux/tree/v6.12/drivers/net/wireless/realtek/rtw88).
Every file carries `GPL-2.0 OR BSD-3-Clause`. anyOS uses them under the
[BSD-3-Clause terms](rtw88/LICENSE). Three places are changed and marked with
"anyOS:" in the source: a received length beyond the buffer drops the frame,
an unknown PCI bridge counts as one that needs care, and the receive rings have
256 entries. `debug.c` and `wow.c` are left out, as are the USB and SDIO transport
implementations and other chips. The shared code includes USB and SDIO headers.

The image build downloads `rtw8723d_fw.bin`, `rtw8821c_fw.bin`,
`rtw8822b_fw.bin` and `rtw8822c_fw.bin` from the linux-firmware release above and verifies their
[checksums](../drivers/network/wlan/rtw88.sha256). The terms are in
`sysroot/System/Drivers/wifi/LICENCE.rtlwifi_firmware.txt`.

## FFmpeg

`ffmpeg/ffmpeg-8.1.4.tar.xz` is the unmodified
[FFmpeg 8.1.4 release archive](https://ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz).
Its SHA-256 is `8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac`.
The [license text](ffmpeg/COPYING.LGPLv2.1) accompanies the loadable
[video provider](../docs/video-codecs.md). Its build options are in
[`build-codecs.sh`](../libs/libvideo/build-codecs.sh). MXE builds its AAC
encoder and decoder for macOS programs, see
[`build.sh`](../system/mxe/codec/build.sh), and decoders for films, see
[`build_mxe_video.py`](../scripts/build_mxe_video.py).

## OpenH264

`openh264/openh264-2.6.0-encoder.tar.xz` holds the folders `codec/api`,
`codec/common`, `codec/encoder` and `codec/processing` of
[OpenH264 2.6.0](https://github.com/cisco/openh264/releases/tag/v2.6.0),
unchanged. Decoder, tests and their films are left out. macOS programs encode
H.264 with it, see [`build_mxe_video.py`](../scripts/build_mxe_video.py). The
[license text](openh264/LICENSE) accompanies the program that contains it.

## LLVM runtimes

`llvm-runtimes` holds unmodified parts of the official
[LLVM 21.1.8 source archive](https://github.com/llvm/llvm-project/releases/tag/llvmorg-21.1.8)
(SHA-256 `4633a23617fa31a3ea51242586ea7fb1da7140e426bd62fc164261fe036aa142`):
libunwind, libc++abi, libc++ and the files of LLVM libc that libc++ includes.
MXE builds them for macOS programs. They are under the
[Apache License 2.0 with LLVM exceptions](llvm-runtimes/LICENSE.TXT), which
also names the older licenses of some files.

## CoreFoundation and ICU

`corefoundation` is the open CoreFoundation of
[swift-corelibs-foundation](https://github.com/swiftlang/swift-corelibs-foundation)
at `a8b50edda6d730571f491f5889bace2c6d4fece4`, under the
[Apache License 2.0 with Runtime Library Exception](corefoundation/LICENSE).
Its [README](corefoundation/README.md) lists the changed files. `icu` holds
unmodified sources of ICU 76 from
[swift-foundation-icu](https://github.com/swiftlang/swift-foundation-icu) at
`314c6208a0d75a8a9865d129322639bb0fe75dca`, under the
[Unicode License V3](icu/LICENSE), with [reduced data](icu/README.md). MXE
builds both for macOS programs.

## dash

`dash` holds the sources of [dash 0.5.12](http://gondor.apana.org.au/~herbert/dash/files/dash-0.5.12.tar.gz)
(SHA-256 `6a474ac46e8b0b32916c4c60df694c82058d3297d8b385b74508030ca4a8f28a`)
with the files that its build generates, unmodified and under the
[BSD license](dash/LICENSE). `config.h` and `signames.c` were written for anyOS;
the generator of the original signal table is under the GPL and not included.

## toybox

`toybox` holds the sources of [toybox 0.8.13](https://landley.net/toybox/downloads/toybox-0.8.13.tar.gz)
(SHA-256 `9d4c124d7d731a2db399f6278baa2b42c2e3511f610c6ad30cc3f1a52581334b`) that MXE needs
for the command line tools of macOS programs, under the [0BSD license](toybox/LICENSE).
`generated` comes from its own build with the options for macOS. Two files are changed,
marked with "anyOS": `bzcat.c` reads files of several bzip2 streams and ends with an empty one, `tar.c` accepts the
options of the `tar` of macOS that turn off its additions.

## bzip2

`bzip2` holds the program and library sources of
[bzip2 1.0.8](https://sourceware.org/pub/bzip2/bzip2-1.0.8.tar.gz)
(SHA-256 `ab5a03176ee106d3f0fa90e381da478ddae405918153cca248e682cd0c4a2269`), unmodified and
under its [license](bzip2/LICENSE). MXE builds both for macOS programs.

## curl and zlib

`curl` holds the library sources of [curl 8.11.1](https://curl.se/download/curl-8.11.1.tar.xz)
(SHA-256 `c7ca7db48b0909743eaef34250da02c19bc61d4f1dcedd6603f109409536ab56`)
without the parts for other TLS libraries, under the [curl license](curl/COPYING).
`zlib` holds the library sources of [zlib 1.3.1](https://github.com/madler/zlib/releases/tag/v1.3.1)
(SHA-256 `9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23`),
under the [zlib license](zlib/LICENSE). MXE builds both for macOS programs.

## libxml2, libxslt, expat, libffi and SQLite

MXE builds these for macOS programs, which expect them in the system. All files are
unmodified; the settings are in `system/mxe/xml` and `system/mxe/ffi`.

| Directory | Source | SHA-256 | License |
|-----------|--------|---------|---------|
| `libxml2` | [libxml2 2.13.9](https://download.gnome.org/sources/libxml2/2.13/libxml2-2.13.9.tar.xz), the library without FTP, HTTP and LZMA | `a2c9ae7b770da34860050c309f903221c67830c86e4a7e760692b803df95143a` | [MIT](libxml2/Copyright) |
| `libxslt` | [libxslt 1.1.43](https://download.gnome.org/sources/libxslt/1.1/libxslt-1.1.43.tar.xz) with libexslt | `5a3d6b383ca5afc235b171118e90f5ff6aa27e9fea3303065231a6d403f0183a` | [MIT](libxslt/Copyright) |
| `expat` | [expat 2.11.0](https://github.com/libexpat/libexpat/releases/download/R_2_11_0/expat-2.11.0.tar.gz), the library | `b3e3fcbb629e4d357a9cc0af5b146b85959bcf1cefe87e529d2c0a9234be737f` | [MIT](expat/COPYING) |
| `libffi` | [libffi 3.5.2](https://github.com/libffi/libffi/releases/download/v3.5.2/libffi-3.5.2.tar.gz), the parts for x86-64 and ARM64 | `f3a3082a23b37c293a4fcd1053147b371f2ff91fa7ea1b2a52e335676bac82dc` | [MIT](libffi/LICENSE) |
| `sqlite` | [SQLite 3.55.0](https://www.sqlite.org/2026/sqlite-amalgamation-3550000.zip) | `c3408626159420e3096ff78825648787eb92e3e1250ecbae1ea096cfeb1fd782` | public domain |

## Natural Earth

The map of time zones in the guided start (`system/compositor/settings/src/introduction/zones.map`) is computed by
`tools/zone_map.py` from [Natural Earth 5.1.2](https://github.com/nvkelso/natural-earth-vector/tree/v5.1.2), which is
in the public domain, and from the public domain list of zones of the tz database. The source files are not kept here.

| File | SHA-256 |
|---|---|
| `geojson/ne_50m_admin_0_countries.geojson` | `3e458fc036ad0a66411f2c1e6cac49c5d7bfb81cb1123bc513b22511a2b7fdeb` |
| `geojson/ne_10m_time_zones.geojson` | `aa52ab97e5f906693f31fe2e625c9d6be78a4e74fcd4142a7261235b355cacfe` |

## NTFS-3G

The NTFS resize helper uses the unmodified Debian
[2022.10.3 original archive and 1+deb12u3 Debian source changes](https://deb.debian.org/debian/pool/main/n/ntfs-3g/).
The exact archive hashes are recorded in
[`ntfs-3g/build-bridge.py`](ntfs-3g/build-bridge.py). The build applies
both Debian security patches in their published order, then
[`ntfs-3g/planner.patch`](ntfs-3g/planner.patch).
Corresponding source, build script, GPL-2.0 and LGPL license texts are
included with the helper. The adapter only communicates with an anyOS
native planner through a private stream.

## uACPI

The x86 kernel builds the include and source directories from
[uACPI 7.0.0](https://github.com/uACPI/uACPI/tree/686a9a52d9ad72690406d7cada82801377d5e2fa).
anyOS adds the opt-in `UACPI_FLAG_AML_LOAD_FATAL` in `uacpi.h` and `uacpi.c`
so input discovery can stop on an incomplete firmware namespace, and the
optional `UACPI_GPE_OBSERVER` in `event.c`, which names the source of an event.
The [MIT license](uacpi/LICENSE) accompanies the sources.

## virtio-win

`virtio-win` holds the unmodified signed Windows 10 x64 drivers netkvm, viostor
and vioscsi with their INF and catalog files from the Fedora
[virtio-win 0.1.302 ISO](https://fedorapeople.org/groups/virt/virtio-win/direct-downloads/archive-virtio/)
under its [BSD-3-Clause license](virtio-win/LICENSE). `SHA256SUMS` covers the
files. Programs for Windows itself and debug symbols are left out. The source
is [kvm-guest-drivers-windows](https://github.com/virtio-win/kvm-guest-drivers-windows).

## CLAPACK

`clapack/clapack-3.2.1-selected.tar.xz` holds 722 unmodified files of
[CLAPACK 3.2.1](https://www.netlib.org/clapack/clapack-3.2.1-CMAKE.tgz): all of
BLAS and the parts of LAPACK that programs for macOS have asked for so far,
with everything these need. SHA-256 of the original archive:
`0b3f782bc24845d85f36bafbff0f2f1384dc72df730fda4e7924ec1a70baca5a`.
The [license](clapack/COPYING) is BSD with three clauses. The functions of the
Fortran runtime are our own (`system/mxe/clapack`). The Accelerate framework of
MXE uses it.
