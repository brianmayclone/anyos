#!/bin/sh
# Debian's secret-tool against the anyOS keyring. Run with lxe gui --user:
# "write", then in a new start "read", and "other" from another program path.
set -e
case "$1" in
write)
    printf geheim | secret-tool store --label=Mail account anna server one
    printf anders | secret-tool store --label=Ben account ben server one
    test "$(secret-tool lookup account anna)" = geheim ;;
read)
    test "$(secret-tool lookup account anna)" = geheim
    test "$(secret-tool lookup account ben)" = anders
    test "$(secret-tool search --all server one 2>/dev/null | grep -c '^secret = ')" = 2
    secret-tool clear account ben
    ! secret-tool lookup account ben ;;
other)
    ! secret-tool lookup account anna ;;
esac
echo "desktop $XDG_CURRENT_DESKTOP"
echo "LXE_SECRETS_OK $1"
