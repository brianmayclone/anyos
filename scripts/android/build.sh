#!/bin/sh
# build.sh SOURCES OUTPUT [TARGET…]: compile the Android system files of AXE.
# Runs without network, with 8 jobs, 24 GB of memory and low priority. Takes
# hours and about 100 GB in OUTPUT. A second run goes on where the first ended.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
src=$(cd "$1" && pwd); mkdir -p "$2"; out=$(cd "$2" && pwd); shift 2
# The compiler embeds absolute paths. android_licenses.py maps these two
# sandbox directories back to the caller's folders when reading metadata.
tree=/mnt/axe/src
output=/mnt/axe/out
sed "s#^#$output/target/product/axe/#" "$here/files.txt" > "$src/device/anyos/axe/goal.txt"
mkdir -p "$out/home"
# Everybody knows the test keys of Android, and an app signed with one would count as a part of
# the system. So this build makes keys of its own. Nobody needs them again: keep them out of sight.
keys="$src/device/anyos/axe/keys"; mkdir -p "$keys"; chmod 700 "$keys"
for key in testkey platform shared media networkstack bluetooth nfc sdk_sandbox; do
    [ ! -s "$keys/$key.pk8" ] || continue
    openssl req -x509 -newkey rsa:3072 -sha256 -nodes -days 10950 -subj "/CN=Android on anyOS $key" \
        -keyout "$keys/$key.pem" -out "$keys/$key.x509.pem" 2>/dev/null
    openssl pkcs8 -topk8 -nocrypt -outform DER -in "$keys/$key.pem" -out "$keys/$key.pk8"
    rm "$keys/$key.pem"
done
# What must not be part of the result is not even visible: the Android SDK, AAC, Adobe's DNG.
hide=
for d in prebuilts/sdk prebuilts/tools external/aac external/dng_sdk packages/modules/Virtualization; do
    [ ! -d "$src/$d" ] || hide="$hide --tmpfs $tree/$d"
done
exec systemd-run --user --scope --quiet -p MemoryMax=24G -p MemorySwapMax=0 -p CPUQuota=800% nice -n 19 ionice -c3 \
    bwrap --bind / / --dev-bind /dev /dev --proc /proc --unshare-net --unshare-uts --hostname build \
    --tmpfs /mnt --bind "$src" "$tree" --bind "$out" "$output" --chdir "$tree" $hide \
    env -i PATH=/usr/bin:/bin HOME="$output/home" USER=anyos TERM=dumb LANG=C.UTF-8 OUT_DIR="$output" \
    BUILD_USERNAME=anyos BUILD_HOSTNAME=build \
    TARGET_PRODUCT=axe_x86_64 TARGET_RELEASE=ap2a TARGET_BUILD_VARIANT=user TARGET_BUILD_TYPE=release BUILD_NUMBER=anyos \
    ALLOW_MISSING_DEPENDENCIES=true SOONG_ALLOW_MISSING_DEPENDENCIES=true WITHOUT_CHECK_API=true \
    MODULE_BUILD_FROM_SOURCE=true ART_MODULE_BUILD_FROM_SOURCE=true BUILD_FROM_SOURCE_STUB=true \
    build/soong/soong_ui.bash --make-mode -j8 "${@:-axe-files}"
