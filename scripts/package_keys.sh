#!/bin/bash
# package_keys.sh FOLDER...: makes the keys for packages, once.
#
# Two root keys (the second one replaces the first one day), the key for
# packages of the anyOS project, and the first list of publishers. The secret
# keys go into every FOLDER as one file, encrypted with a password that gpg
# asks for. They never lie on a disk unencrypted. The public part goes into
# sysroot/System/etc/packages. See docs/packages.md.
set -euo pipefail
umask 077
GPG_TTY=$(tty) && export GPG_TTY || unset GPG_TTY
cd "$(dirname "$0")/.."
name=anyos-package-keys.tar.gpg
public=${PUBLIC:-sysroot/System/etc/packages}
[ $# -gt 0 ] || { sed -n '2,8s/^# \?//p' "$0"; exit 1; }
[ ! -e "$public/roots" ] || { echo "There are keys already: $public/roots"; exit 1; }
for folder; do
  mkdir -p "$folder"
  [ ! -e "$folder/$name" ] || { echo "There is a file already: $folder/$name"; exit 1; }
done
make=${ANYPKG_MAKE:-build/hosttest/x86_64-unknown-linux-gnu/release/anypkg-make}
[ -x "$make" ] || { echo "Build anypkg-make first, see docs/packages.md"; exit 1; }

# Memory, not a disk
work=$(mktemp -d /dev/shm/anypkg.XXXXXX)
trap 'rm -rf "$work"' EXIT
mkdir "$work/secret" "$work/public"
for key in root-1 root-2 anyos; do
  "$make" key "$work/secret/$key.key" > "$work/$key.public"
done
cat "$work/root-1.public" "$work/root-2.public" > "$work/public/roots"
printf 'anypkg-publishers 1\nserial 1\npublisher %s org.anyos.*,com.anyos.* - anyOS\n' "$(cat "$work/anyos.public")" > "$work/list"
"$make" publishers "$work/list" "$work/secret/root-1.key" "$work/public/publishers"

tar -C "$work/secret" -cf "$work/keys.tar" .
echo "Choose a password. It is needed for every new signature, and nobody can recover it."
gpg ${GPG_OPTIONS:-} --quiet --no-symkey-cache --symmetric --cipher-algo AES256 \
  --s2k-mode 3 --s2k-digest-algo SHA512 --s2k-count 65011712 -o "$work/$name" "$work/keys.tar"
echo "Enter it once more, to be sure that the file can be opened."
gpg ${GPG_OPTIONS:-} --quiet --no-symkey-cache -o "$work/again.tar" --decrypt "$work/$name"
cmp "$work/keys.tar" "$work/again.tar"
for folder; do
  cp "$work/$name" "$folder/$name"
  sync "$folder/$name"
  cmp "$work/$name" "$folder/$name"
  echo "Saved $folder/$name"
done
mkdir -p "$public"
install -m 644 "$work/public/roots" "$work/public/publishers" "$public/"
echo "Done. Public part: $public"
