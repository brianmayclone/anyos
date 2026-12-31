# ============================================================
# Licence texts of the parts that are compiled into anyOS
# ============================================================
# The only list of them. tests/licenses.py stops when a licence text in the
# sources is in neither of the two parts.

# "NAME|FILE" goes to /System/share/licenses/NAME/
set(ANYOS_LICENSES
  "anyos|LICENSE"
  "aquantia|drivers/network/aquantia/LICENSE"
  "atheros|drivers/network/atheros/LICENSE"
  "bearssl|third_party/bearssl/LICENSE.txt"
  "brotli-decompressor|libs/libfont/THIRD-PARTY-NOTICES"
  "bzip2|third_party/bzip2/LICENSE"
  "corefoundation|third_party/corefoundation/LICENSE"
  "curl|third_party/curl/COPYING"
  "dash|third_party/dash/LICENSE"
  "expat|third_party/expat/COPYING"
  "fuse-proto|third_party/fuse-proto/LICENSE"
  "icu|third_party/icu/LICENSE"
  "icu|third_party/icu/LICENSE-swift.md"
  "libffi|third_party/libffi/LICENSE"
  "libxml2|third_party/libxml2/Copyright"
  "libxslt|third_party/libxslt/Copyright"
  "llvm-runtimes|third_party/llvm-runtimes/LICENSE.TXT"
  "mimalloc|third_party/mimalloc/LICENSE"
  "minimp3|third_party/minimp3/LICENSE"
  "ovmf|third_party/ovmf/COPYRIGHT.debian"
  "public-suffix-list|libs/libpublicsuffix/LICENSE-MPL-2.0-NOTICE.txt"
  "realtek|drivers/network/realtek/LICENSE"
  "rtw88|third_party/rtw88/LICENSE"
  "rtw89|third_party/rtw89/LICENSE"
  "seabios|third_party/seabios/COPYRIGHT.debian"
  "tabler-icons|third_party/tabler-icons/LICENSE"
  "toybox|third_party/toybox/LICENSE"
  "uacpi|third_party/uacpi/LICENSE"
  "webp|libs/libimage/src/webp/codec/LICENSE-MIT"
  "winget-pkgs|libs/libmsstore/winget/LICENSE"
  "wpa_core|third_party/wpa_core/LICENSE"
  "wpa_core|third_party/wpa_core/PATENTS"
  "zlib|third_party/zlib/LICENSE"
  "zlib-wxe|third_party/libgit2/deps/zlib/LICENSE"
)

# "FILE|REASON" is installed by another step, or not part of the image
set(ANYOS_LICENSES_ELSEWHERE
  "libs/libwifi/LICENSE.wpa_core|the same text as in third_party/wpa_core"
  "libs/libwifi/PATENTS.wpa_core|the same text as in third_party/wpa_core"
  "scripts/android/device/trove/LICENSE|only used by the Android build tool metalava"
  "tests/drivers/mediatek/LICENSE|only used by the offline MT792x firmware tests"
  "third_party/clapack/COPYING|system/mxe/libraries.py installs it"
  "third_party/ffmpeg/COPYING.LGPLv2.1|cmake/Video.cmake installs it"
  "third_party/libgit2/COPYING|only its zlib is compiled"
  "third_party/libgit2/deps/llhttp/LICENSE-MIT|only its zlib is compiled"
  "third_party/libgit2/deps/pcre/COPYING|only its zlib is compiled"
  "third_party/libgit2/deps/pcre/LICENCE|only its zlib is compiled"
  "third_party/libgit2/deps/pcre/cmake/COPYING-CMAKE-SCRIPTS|only its zlib is compiled"
  "third_party/libgit2/deps/winhttp/COPYING.GPL|only its zlib is compiled"
  "third_party/libgit2/deps/winhttp/COPYING.LGPL|only its zlib is compiled"
  "third_party/libgit2/examples/COPYING|only its zlib is compiled"
  "third_party/ntfs-3g/COPYING|cmake/UserPrograms.cmake installs it with the source"
  "third_party/ntfs-3g/COPYING.LIB|cmake/UserPrograms.cmake installs it with the source"
  "third_party/openh264/LICENSE|scripts/build_mxe_video.py installs it"
  "third_party/virtio-win/LICENSE|cmake/UserPrograms.cmake installs it beside the drivers"
  "tools/forger-voices/LICENSE-music.txt|tools/forger-voices/music.py packs it as LICENSE.txt with the music"
  "tools/forger-voices/LICENSE-voices.txt|tools/forger-voices/make.py packs it as LICENSE.txt with the voices"
)

foreach(_entry IN LISTS ANYOS_LICENSES)
  string(REPLACE "|" ";" _entry "${_entry}")
  list(GET _entry 0 _name)
  list(GET _entry 1 _file)
  get_filename_component(_text "${_file}" NAME)
  set(_target "${SYSROOT_DIR}/System/share/licenses/${_name}/${_text}")
  add_custom_command(OUTPUT "${_target}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${SYSROOT_DIR}/System/share/licenses/${_name}"
    COMMAND ${CMAKE_COMMAND} -E copy "${CMAKE_SOURCE_DIR}/${_file}" "${_target}"
    DEPENDS "${CMAKE_SOURCE_DIR}/${_file}" "${SYSROOT_DIR}/.stamp"
    VERBATIM)
  list(APPEND SYSTEM_BINS "${_target}")
endforeach()
