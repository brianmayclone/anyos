#!/bin/bash
# Host integration test with real OpenLDAP and the login TLS implementation.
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
clang -fdeclspec -Wno-ignored-attributes tests/directory_identity.c -o "$work/identity"
"$work/identity"
ssl=$PWD/third_party/bearssl
cc -I"$ssl/inc" -c system/compositor/login/tls.c -o "$work/tls.o"
rustc +stable --edition 2021 --test tests/directory_login.rs -o "$work/test" \
    -C relocation-model=static -C link-arg="$work/tls.o" -C link-arg="$ssl/build_x64/libbearssl_x64.a"
cd "$work"
schema=${LDAP_SCHEMA_PATH:-/etc/ldap/schema}
modules=${LDAP_MODULE_PATH:-/usr/lib/ldap}
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=127.0.0.1 \
    -addext subjectAltName=IP:127.0.0.1 -keyout key -out cert >openssl.log 2>&1
openssl rand -hex 24 | tr -d '\n' >pass
openssl rand -hex 24 | tr -d '\n' >admin
mkdir db
cat >slapd.conf <<END
include $schema/core.schema
include $schema/cosine.schema
include $schema/inetorgperson.schema
pidfile $work/slapd.pid
argsfile $work/slapd.args
modulepath $modules
moduleload back_mdb
moduleload memberof
TLSCertificateFile $work/cert
TLSCertificateKeyFile $work/key
database mdb
directory $work/db
suffix "dc=lab,dc=test"
rootdn "cn=admin,dc=lab,dc=test"
rootpw $(slappasswd -T admin)
overlay memberof
END
slapd -f "$work/slapd.conf" -h ldaps://127.0.0.1:16636 -d 0 >slapd.log 2>&1 &
pid=$!
export LDAPTLS_CACERT="$work/cert"
for _ in {1..100}; do
    kill -0 "$pid"
    if ldapwhoami -x -H ldaps://127.0.0.1:16636 >/dev/null 2>&1; then break; fi
    sleep .05
done
kill -0 "$pid"
ldapadd -x -H ldaps://127.0.0.1:16636 -D cn=admin,dc=lab,dc=test -y admin <<END
dn: dc=lab,dc=test
objectClass: domain
dc: lab

dn: uid=alice,dc=lab,dc=test
objectClass: inetOrgPerson
uid: alice
cn: Alice
sn: Test
userPassword: $(slappasswd -T pass)

dn: cn=allowed,dc=lab,dc=test
objectClass: groupOfNames
cn: allowed
member: uid=alice,dc=lab,dc=test
END
uuid=$(ldapsearch -x -H ldaps://127.0.0.1:16636 -b uid=alice,dc=lab,dc=test -s base entryUUID | awk '/^entryUUID:/{print $2}')
pin=$(openssl x509 -in cert -outform DER | sha256sum | cut -d' ' -f1)
echo "ldap|127.0.0.1|$pin|alice@lab.test|uid=alice,dc=lab,dc=test|$uuid|cn=allowed,dc=lab,dc=test" >profile
./test
