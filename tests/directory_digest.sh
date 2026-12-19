#!/bin/bash
# Test the kernel's precise profile encoding against known answers and an
# independent SHA-256 implementation across representative profile lengths.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -r -- "$work"' EXIT
cp Cargo.lock "$work/"
{
    printf '[workspace]\n[package]\nname="directory-digest"\nversion="0.1.0"\nedition="2021"\n[dependencies]\n'
    grep '^sha2 = ' kernel/Cargo.toml
} >"$work/Cargo.toml"
mkdir "$work/src"
cp kernel/src/task/users/profile_digest.rs "$work/src/"
cat >"$work/src/main.rs" <<'RS'
mod profile_digest;
fn main() {
    use profile_digest::matches;
    assert!(matches(b"", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"));
    assert!(matches(b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    for row in std::io::stdin().lines() {
        let row = row.unwrap();
        let (length, expected) = row.split_once(' ').unwrap();
        let mut bytes = vec![b'a'; length.parse().unwrap()];
        assert!(matches(&bytes, expected));
        bytes.push(b'\n');
        assert!(!matches(&bytes, expected));
    }
}
RS
python3 -c 'import hashlib
for n in [1, 55, 56, 63, 64, 65, 182, 183, 184, 255, 512, 4096]:
    print(n, hashlib.sha256(b"a" * n).hexdigest())' |
    cargo +stable run --offline --quiet --manifest-path "$work/Cargo.toml"
