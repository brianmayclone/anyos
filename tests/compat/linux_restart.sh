# linux_restart.sh leave | check : what is left of running programs after the computer was switched off.
# "leave" runs before, "check" after the restart.
fail() { echo "linux_restart: FAIL $1"; exit 1; }
case $1 in
leave)
    mkdir -p /tmp/restart/deep /run/restart || fail "folders"
    for file in /tmp/restart/deep/file /tmp/.restart.lock /dev/shm/restart /run/restart.pid /run/restart/pid /var/tmp/restart; do
        echo $$ > "$file" || fail "$file"
    done
    ln -sfn /opt /tmp/restart/link || fail "link"
    ;;
check)
    [ -z "$(ls -A /tmp /dev/shm | grep restart)" ] || fail "old temporary files"
    [ ! -e /run/restart.pid ] && [ ! -e /run/restart/pid ] || fail "old files in /run"
    # Packages create theirs only once. /var/tmp is for files that stay.
    [ -d /run/restart ] || fail "a folder in /run is gone"
    [ -s /var/tmp/restart ] || fail "/var/tmp was emptied"
    [ -s /opt/linux_restart.sh ] || fail "deleted through a link"
    [ "$(stat -c '%a %u %g' /tmp)" = "1777 0 0" ] || fail "/tmp has other permissions"
    # Otherwise an old number in a lock file soon belongs to a running program.
    [ $$ -ge 1000 ] || fail "process numbers start at the same place"
    ;;
*) fail "leave or check" ;;
esac
started=$(sed -n 's/^btime //p' /proc/stat)
up=$(($(date +%s) - started - $(cut -d. -f1 /proc/uptime)))
[ $up -ge -2 ] && [ $up -le 2 ] || fail "btime is off by $up s"
echo "linux_restart: PASS"
