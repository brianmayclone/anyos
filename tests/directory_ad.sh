#!/usr/bin/env bash
# Run in a disposable Linux network and PID namespace with Samba AD installed.
set -euo pipefail
umask 077
if [[ ${1:-} != --isolated ]]; then
    cd "$(dirname "$0")/.."
    work=$(mktemp -d)
    trap 'rm -r -- "$work"' EXIT
    ssl=$PWD/third_party/bearssl
    suite=tests/directory_login.rs
    transport=system/compositor/login/tls.c
    if [[ ${1:-} = --join ]]; then
        suite=tests/domain_join.rs
        transport=system/compositor/settings/tls.c
    fi
    cc -I"$ssl/inc" -c "$transport" -o "$work/tls.o"
    rustc +stable --edition 2021 --test "$suite" -o "$work/test" \
        -C relocation-model=static -C link-arg="$work/tls.o" \
        -C link-arg="$ssl/build_x64/libbearssl_x64.a"
    unshare --user --map-root-user --net --mount --pid --fork --mount-proc \
        bash tests/directory_ad.sh --isolated "$work/test" "${1:-}"
    exit
fi
[[ $$ = 1 ]]
[[ $(ip -o link show | wc -l) = 1 ]]
ip link set lo up
mount -t tmpfs tmpfs /run
mkdir /run/samba
cp "$2" /run/test
cp scripts/directory_policy.py /run/
cd /run
d=/run/dc
conf=$d/etc/smb.conf
samba-tool domain provision --realm=LAB.TEST --domain=LAB --server-role=dc \
    --host-name=dc --host-ip=127.0.0.1 --dns-backend=SAMBA_INTERNAL --targetdir="$d" \
    --option='interfaces=lo' --option='bind interfaces only=yes' \
    --option='log file=/run/log.%m' --option="posix:eadb=$d/private/eadb.tdb" \
    >provision.log 2>&1 || { echo 'Failed to provision disposable DC' >&2; exit 1; }
samba-tool group add allowed -s "$conf"
python3 - <<'PY'
import secrets
from pathlib import Path
from samba.auth import system_session
from samba.param import LoadParm
from samba.samdb import SamDB

lp = LoadParm()
lp.load('dc/etc/smb.conf')
db = SamDB(url=lp.samdb_url(), session_info=system_session(), lp=lp)
password = secrets.token_hex(24) + 'Mm2!'
db.newuser('alice', password)
Path('pass').write_text(password)
PY
samba-tool group addmembers allowed alice -s "$conf"
if [[ ${3:-} = --join ]]; then
    # Synthetic directory in the isolated lab only.
    samba-tool group addmembers 'Domain Admins' alice -s "$conf"
    python3 -c 'import secrets; print(secrets.token_hex(30)+"Mm2!",end="")' >machine
fi
samba -i -M single -s "$conf" --option='server services=ldap' --option="pid directory=$d" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
for i in {1..100}; do
    kill -0 "$pid"
    if ss -ltn | grep -q ':636 '; then break; fi
    sleep .1
done
openssl x509 -in dc/private/tls/cert.pem -outform DER | sha256sum | cut -d' ' -f1 >pin
if [[ ${3:-} = --join ]]; then
    openssl x509 -in dc/private/tls/ca.pem -outform DER >ca.der
    ./test --exact test_tls::enterprise_trust --ignored
    ./test --exact domain::private_join --ignored
    exit
fi
for mode in missing allowed closed; do
    python3 - "$mode" <<'PY'
import sys
from pathlib import Path
import ldb
from samba.auth import system_session
from samba.param import LoadParm
from samba.samdb import SamDB

lp = LoadParm()
lp.load('dc/etc/smb.conf')
db = SamDB(url=lp.samdb_url(), session_info=system_session(), lp=lp)
dn = 'CN=alice,CN=Users,DC=lab,DC=test'
row = db.search(base=dn, scope=ldb.SCOPE_BASE, attrs=['objectGUID', 'logonHours', 'objectSid'])[0]
guid = bytes(row['objectGUID'][0]).hex()
pin = Path('pin').read_text().strip()
Path('profile').write_text(f'ad|127.0.0.1|{pin}|alice@lab.test|{dn}|{guid}|CN=allowed,CN=Users,DC=lab,DC=test')
from directory_policy import compile_profile
group = db.search(base='CN=allowed,CN=Users,DC=lab,DC=test', scope=ldb.SCOPE_BASE, attrs=['objectSid'])[0]
from samba.dcerpc.security import dom_sid
from samba.ndr import ndr_unpack
user_sid, group_sid = [str(ndr_unpack(dom_sid, entry['objectSid'][0])) for entry in (row, group)]
for label, allow, deny in [('group', group_sid, ''), ('user', user_sid, ''),
                            ('conflict', user_sid, group_sid), ('empty', '', ''),
                            ('everyone', 'S-1-1-0', ''), ('interactive', 'S-1-5-4', ''),
                            ('authenticated', 'S-1-5-11', ''), ('excluded', user_sid, 'S-1-1-0')]:
    template = ('[Privilege Rights]\nSeInteractiveLogonRight = ' + ('*' + allow if allow else '') +
                '\nSeDenyInteractiveLogonRight = ' + ('*' + deny if deny else ''))
    Path(label).write_bytes(compile_profile(Path('profile').read_text() + '|logonHours', template))
mode = sys.argv[1]
if mode == 'missing' and 'logonHours' not in row:
    sys.exit()
m = ldb.Message()
m.dn = row.dn
hours = [] if mode == 'missing' else [bytes([255 if mode == 'allowed' else 0]) * 21]
m['logonHours'] = ldb.MessageElement(hours, ldb.FLAG_MOD_REPLACE, 'logonHours')
db.modify(m)
PY
    echo "Testing AD logonHours ($mode)"
    AD_TEST_MODE=$mode ./test --exact private_ad --ignored
done
