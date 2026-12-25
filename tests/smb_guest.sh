#!/bin/bash
# Linux, smbd on PATH, no administrative privileges required.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
work=$(mktemp -d)
pid=
cleanup() {
    if [[ -n "$pid" ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" || true
        # The server itself ends a moment after bwrap.
        while (: </dev/tcp/127.0.0.1/15445) 2>/dev/null; do sleep .05; done
    fi
    rm -r -- "$work"
}
trap cleanup EXIT
mkdir "$work"/{tmp,files,dfs,work,full}
ln -s 'msdfs:127.0.0.1\public' "$work/dfs/link"
ln -s 'msdfs:127.0.0.1\private' "$work/dfs/private_link"
mkdir "$work/dfs/local"
echo ok >"$work/files/hello.txt"
chmod 755 "$work"/{files,dfs}
chmod 777 "$work"/{work,full}
chmod 644 "$work/files/hello.txt"
(
cd "$work"
cat >smb.conf <<END
[global]
netbios name = TESTLAB
security = user
server role = standalone server
guest account = $(id -un)
server min protocol = SMB2_02
map to guest = Bad User
smb ports = 15445
interfaces = 127.0.0.1
bind interfaces only = yes
disable netbios = yes
load printers = no
printing = bsd
printcap name = /dev/null
lock directory = $PWD/tmp
state directory = $PWD/tmp
cache directory = $PWD/tmp
pid directory = $PWD/tmp
private dir = $PWD/tmp
ncalrpc dir = $PWD/tmp
log file = $PWD/tmp/log
[public]
path = $PWD/files
read only = yes
guest ok = yes
[work]
path = $PWD/work
read only = no
guest ok = yes
create mask = 0666
force create mode = 0666
force directory mode = 0777
[full]
path = $PWD/full
read only = no
guest ok = yes
create mask = 0666
force create mode = 0666
force directory mode = 0777
[dfs]
path = $PWD/dfs
guest ok = yes
msdfs root = yes
[namespace]
path = $PWD/dfs
guest ok = no
msdfs root = yes
valid users = $(id -un)
[private]
path = $PWD/files
read only = yes
guest ok = no
valid users = $(id -un)
END
)
export SMB_FIXTURE_WORK=$work/work SMB_FIXTURE_USER=$(id -un) SMB_FIXTURE_PASS=$work/password
python3 -c 'import secrets; print(secrets.token_hex(24))' >"$work/password"
cat "$work/password" "$work/password" | pdbedit -s "$work/smb.conf" -a -u "$SMB_FIXTURE_USER" -t >"$work/pdb.log" 2>&1 || { tail -5 "$work/pdb.log";exit 1; }
cp Cargo.lock "$work/"
{
 printf '[workspace]\n[package]\nname="smb-guest"\nversion="0.1.0"\nedition="2021"\n[lib]\npath="%s/tests/smb_guest.rs"\n[dependencies]\n' "$PWD"
 grep -E '^(hmac|md4|md-5|subtle|zeroize) =' kernel/Cargo.toml
} >"$work/Cargo.toml"
limited=()
# A share with little space, without privileges.
if command -v bwrap >/dev/null; then
    limited=(bwrap --die-with-parent --unshare-pid --dev-bind / / --perms 0777 --size 8388608 --tmpfs "$work/full")
    export SMB_FIXTURE_FULL=1
fi
"${limited[@]}" smbd --configfile="$work/smb.conf" --foreground --debug-stdout -d 2 >"$work/server.log" 2>&1 &
pid=$!
for _ in {1..600}; do
    kill -0 "$pid"
    if (: </dev/tcp/127.0.0.1/15445) 2>/dev/null; then break; fi
    sleep .05
done
kill -0 "$pid"
# The tests put files into the shares that the guest has to read.
umask 022
cargo +stable test --offline --manifest-path "$work/Cargo.toml" --lib -- --include-ignored --test-threads=1
