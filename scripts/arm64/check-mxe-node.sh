#!/usr/bin/env bash
# check-mxe-node.sh STAGED_SYSTEM_MXE DARWIN_ARM64_NODE [MXE_HOST]
# Optional local tests. Each process gets a fresh isolated network and /tmp.
# Pass .work/mxe-full/System/mxe from build-mxe-guest.py --full and a local Node executable.
# Keep stdout and stderr as regular files to test each feature independently of pipe support.
set -euo pipefail
if (( $# < 2 || $# > 3 )); then
    echo "usage: $0 STAGED_SYSTEM_MXE DARWIN_ARM64_NODE [MXE_HOST]" >&2
    exit 2
fi
root=$(realpath -e "$1")
node=$(realpath -e "$2")
host=$(realpath -e "${3:-$root/bin/mxe-host}")
probe=$(realpath -e "$(dirname "$0")/../../tests/compat/mxe_node_arm64.cjs")
work=$(mktemp -d)
trap 'rm -f "$work/case0.macho" "$work/output" "$work/errors"; rmdir "$work"' EXIT
cp "$root/tests/case0.macho" "$work/case0.macho"
chmod 500 "$work/case0.macho"
ulimit -c 0
failed=0
for name in files worker child http; do
    status=0
    timeout -k 2 20 bwrap --unshare-all --die-with-parent --new-session --cap-drop ALL \
        --clearenv --setenv HOME /tmp --setenv TMPDIR /tmp --setenv LANG C --setenv MXE_ROOT /mxe \
        --ro-bind "$host" /host --ro-bind "$root/root-arm64" /mxe --ro-bind "$node" /bin/node \
        --ro-bind "$probe" /tests/node.cjs --ro-bind "$work/case0.macho" /tests/case0.macho \
        --dev /dev --proc /proc --tmpfs /tmp --chdir /tmp \
        -- /host /bin/node /tests/node.cjs "$name" </dev/null >"$work/output" 2>"$work/errors" || status=$?
    cat "$work/errors" >&2
    output=$(cat "$work/output")
    if [[ $status == 0 && $output == "PASS $name" ]]; then
        echo "$output"
    else
        echo "FAIL $name (exit $status) $output" >&2
        failed=1
    fi
done
exit "$failed"
