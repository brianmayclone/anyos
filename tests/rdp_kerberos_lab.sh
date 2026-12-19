#!/bin/bash
# Linux integration test. Requires MIT krb5-kdc/admin-server and python3-gssapi.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
work=$(mktemp -d)
pid=
cleanup() {
    if [[ -n "$pid" ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" || true
    fi
    rm -r -- "$work"
}
trap cleanup EXIT
export KRB5_CONFIG="$work/krb5.conf" KRB5_KDC_PROFILE="$work/kdc.conf"
export KRB5_KTNAME="$work/accept.keytab" KRB5CCNAME=MEMORY:rdp-test
export RDP_KRB_LAB="$work/password" KRB5RCACHEDIR="$work"
cat >"$KRB5_CONFIG" <<END
[libdefaults]
 default_realm = LAB.TEST
 dns_lookup_kdc = false
[realms]
 LAB.TEST = {
  kdc = 127.0.0.1:19888
 }
END
cat >"$KRB5_KDC_PROFILE" <<END
[kdcdefaults]
 kdc_listen = 127.0.0.1:19888
 kdc_tcp_listen = 127.0.0.1:19888
[realms]
 LAB.TEST = {
  database_name = $work/principal
  key_stash_file = $work/stash
  supported_enctypes = aes256-cts:normal
  default_principal_flags = +preauth
 }
[logging]
 kdc = FILE:$work/kdc.log
END
if [[ -n "${RDP_TEST_DB_MODULE_DIR:-}" ]]; then
    printf "\n[dbmodules]\n db_module_dir = %s\n" "$RDP_TEST_DB_MODULE_DIR" >>"$KRB5_KDC_PROFILE"
fi
# Never put the temporary passwords in argv or test output.
python3 -c 'import secrets; print(secrets.token_hex(32))' >"$RDP_KRB_LAB"
python3 -c 'import secrets; p=secrets.token_hex(32); print(p,p,sep="\n")' |
    kdb5_util create -s >"$work/create.log" 2>&1
{
    printf 'addprinc -pw %s alice\n' "$(cat "$RDP_KRB_LAB")"
    printf 'addprinc -randkey TERMSRV/server.lab.test\n'
    printf 'ktadd -k %s TERMSRV/server.lab.test\n' "$KRB5_KTNAME"
} | kadmin.local >"$work/realm.log" 2>&1
test -s "$KRB5_KTNAME"
krb5kdc -n >"$work/server.log" 2>&1 &
pid=$!
for _ in {1..100}; do
    kill -0 "$pid"
    if grep -q 'commencing operation' "$work/kdc.log" 2>/dev/null; then break; fi
    sleep .05
done
kill -0 "$pid"
bash tests/rdp_pair.sh -- --include-ignored
