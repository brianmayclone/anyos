#!/usr/bin/env bash
# Produce only public catalog data, suitable for a static HTTPS origin.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
version=${2:-$(tr -d '[:space:]' < "$root/VERSION")}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid release version" >&2; exit 1; }
dest="${1:?supply an output directory}/v$version"
mkdir -p "$dest"
for name in catalog.tsv debian.tsv; do
    src="$root/apps/store/$name"
    [[ -s $src && $(wc -c < "$src") -le 131072 ]] || { echo "Invalid $name size" >&2; exit 1; }
    install -m 0644 "$src" "$dest/$name"
done
(cd "$dest" && sha256sum catalog.tsv debian.tsv > SHA256SUMS && sha256sum -c SHA256SUMS)
