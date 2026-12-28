#!/bin/sh
# Debian's secret-tool against the anyOS keyring. Run with lxe gui --user:
# The guest test uses two program paths before and after a reboot.
# The update test uses "other" without adding an index for a second program.
set -e
# "set -e" does not end the script for a command with "!".
none() { if secret-tool lookup account "$1"; then exit 1; fi; }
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
    none ben ;;
third)
    printf fort | secret-tool store --label=Cleo account cleo server one ;;
update)
    # Cleo was removed, but the version before left the record behind.
    none cleo
    test "$(secret-tool lookup account anna)" = geheim
    test "$(secret-tool lookup account ben)" = anders
    test "$(secret-tool search --all server one 2>/dev/null | grep -c '^secret = ')" = 2
    printf neu | secret-tool store --label=Mail account anna server one
    secret-tool clear account ben ;;
back)
    # The version before finds nothing now, but it does not hang or replace any.
    none anna
    if printf falsch | timeout 60 secret-tool store --label=Dora account dora server one; then exit 1; fi ;;
updated)
    test "$(secret-tool lookup account anna)" = neu
    none ben
    test "$(secret-tool search --all server one 2>/dev/null | grep -c '^secret = ')" = 1 ;;
other)
    none anna ;;
independent)
    # A failed lookup alone could mean the second service never started.
    none anna
    printf second | secret-tool store --label=Mail account anna server one
    test "$(secret-tool lookup account anna)" = second ;;
independent_read)
    test "$(secret-tool lookup account anna)" = second
    secret-tool clear account anna
    none anna ;;
*) exit 2 ;;
esac
echo "desktop $XDG_CURRENT_DESKTOP"
echo "LXE_SECRETS_OK $1"
