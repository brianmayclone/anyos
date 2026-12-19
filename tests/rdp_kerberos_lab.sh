#!/bin/bash
# Linux integration test. Requires MIT krb5-kdc/admin-server and python3-gssapi.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
work=$(mktemp -d)
pids=()
cleanup() {
    for pid in "${pids[@]}"; do
        kill "$pid" 2>/dev/null || true
        wait "$pid" || true
    done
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
[domain_realm]
 .east.test = EAST.TEST
[realms]
 EAST.TEST = {
  kdc = 127.0.0.1:19889
 }
 LAB.TEST = {
  kdc = 127.0.0.1:19888
 }
END
python3 -c 'import secrets; print(secrets.token_hex(32))' >"$RDP_KRB_LAB"
python3 -c 'import secrets; print(secrets.token_hex(32))' >"$work/trust"
for realm in LAB.TEST EAST.TEST; do
port=19888
if [[ "$realm" == EAST.TEST ]]; then port=19889; fi
dir="$work/$realm"
mkdir "$dir"
export KRB5_KDC_PROFILE="$dir/kdc.conf"
cat >"$KRB5_KDC_PROFILE" <<END
[kdcdefaults]
 kdc_listen = 127.0.0.1:$port
 kdc_tcp_listen = 127.0.0.1:$port
 host_based_services = TERMSRV
[realms]
 $realm = {
  database_name = $dir/principal
  key_stash_file = $dir/stash
  supported_enctypes = aes256-cts:normal
  default_principal_flags = +preauth
 }
[logging]
 kdc = FILE:$dir/kdc.log
END
if [[ -n "${RDP_TEST_DB_MODULE_DIR:-}" ]]; then
    printf "\n[dbmodules]\n db_module_dir = %s\n" "$RDP_TEST_DB_MODULE_DIR" >>"$KRB5_KDC_PROFILE"
fi
# Never put the temporary passwords in argv or test output.
python3 -c 'import secrets; p=secrets.token_hex(32); print(p,p,sep="\n")' |
    kdb5_util -r "$realm" create -s >"$work/create.log" 2>&1
{
    if [[ "$realm" == LAB.TEST ]]; then
        printf 'addprinc -pw %s alice\n' "$(cat "$RDP_KRB_LAB")"
    fi
    printf 'addprinc -pw %s krbtgt/EAST.TEST@LAB.TEST\n' "$(cat "$work/trust")"
    printf 'addprinc -randkey TERMSRV/server.%s\n' "${realm,,}"
    printf 'ktadd -k %s TERMSRV/server.%s\n' "$KRB5_KTNAME" "${realm,,}"
} | kadmin.local -r "$realm" >"$work/realm.log" 2>&1
test -s "$KRB5_KTNAME"
krb5kdc -r "$realm" -n >"$work/server.log" 2>&1 &
pid=$!
pids+=("$pid")
for _ in {1..100}; do
    kill -0 "$pid"
    if grep -q 'commencing operation' "$dir/kdc.log" 2>/dev/null; then break; fi
    sleep .05
done
kill -0 "$pid"
done
bash tests/rdp_pair.sh -- --include-ignored
