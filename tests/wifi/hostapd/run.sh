#!/bin/bash
# SPDX-License-Identifier: MIT
# Joins networks of the real hostapd with the Wi-Fi client of anyOS, without a
# radio or a network interface. Needs gcc, OpenSSL headers and the unpacked
# source of hostapd 2.11 (https://w1.fi/releases/hostapd-2.11.tar.gz, BSD).
#   tests/wifi/hostapd/run.sh FOLDER_OF_HOSTAPD [NAME OF A CASE]
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
src=$(cd "$1" && pwd)/src
out=${WIFI_BENCH_OUT:-$root/build/wifi-bench}
mkdir -p "$out"
if [ ! -x "$out/ap" ] || [ "$here/ap.c" -nt "$out/ap" ]; then
	(cd "$src" && gcc -O1 -w -ffunction-sections -Wl,--gc-sections \
		-DCONFIG_CRYPTO_INTERNAL -DCONFIG_SHA256 -DCONFIG_SHA384 -DCONFIG_ECC -DCONFIG_SAE \
		-DCONFIG_NO_RANDOM_POOL -DCONFIG_NO_RADIUS -DCONFIG_NO_VLAN -DCONFIG_NO_ACCOUNTING \
		-DCONFIG_DEBUG_FILE -I. -Iutils -o "$out/ap" "$here/ap.c" \
		ap/wpa_auth.c ap/wpa_auth_ie.c ap/pmksa_cache_auth.c \
		common/{wpa_common,ieee802_11_common,hw_features_common,sae,dragonfly}.c \
		utils/{eloop,common,os_unix,wpa_debug,wpabuf,bitfield}.c \
		crypto/{crypto_openssl,sha1-prf,sha256-prf,sha256-kdf,sha384-prf,sha384-kdf,dh_groups,aes-ctr,aes-ccm}.c \
		-lcrypto)
fi
CARGO_TARGET_DIR="$out/target" cargo build -q --offline --manifest-path "$here/Cargo.toml"
exec "$out/target/debug/wifi-bench" "$out/ap" "${@:2}"
