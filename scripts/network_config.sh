#!/bin/bash
# Copyright (c) 2024-2026 Christian Moeller
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT

# Network configuration of a disk image, for build.sh and run.sh (sourced).
# CMake copies build/network-interfaces into the build sysroot as
# /System/etc/network/interfaces. The tracked sysroot/ file stays untouched.

# net_check_option ip|gw|dns VALUE
net_check_option() {
    local octets='((25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])\.){3}(25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])'
    if [ "$1" = ip ]; then
        [ "$2" = dhcp ] && return 0
        if ! [[ "$2" =~ ^${octets}(/([0-9]|[12][0-9]|3[0-2]))?$ ]]; then
            echo "Error: --ip needs an address like 192.168.188.50 or 192.168.188.50/24, or dhcp" >&2
            return 1
        fi
    elif ! [[ "$2" =~ ^${octets}$ ]]; then
        echo "Error: --$1 needs an IPv4 address" >&2
        return 1
    fi
}

# net_static_config ADDR[/PREFIX] GATEWAY DNS: print the interfaces file
net_static_config() {
    local addr="${1%%/*}" prefix=24 m mask
    [[ "$1" == */* ]] && prefix="${1##*/}"
    m=$(( (0xFFFFFFFF << (32 - prefix)) & 0xFFFFFFFF ))
    mask="$(( (m >> 24) & 255 )).$(( (m >> 16) & 255 )).$(( (m >> 8) & 255 )).$(( m & 255 ))"
    printf '# anyOS network interfaces configuration (written by --ip)\n\niface lo loopback\n  address 127.0.0.1\n  netmask 255.0.0.0\n\niface eth0 static\n  address %s\n  netmask %s\n  gateway %s\n  dns %s\n' "$addr" "$mask" "$2" "$3"
}

# net_write_config FILE CONTENT: keep the timestamp when nothing changes, so
# that Ninja only updates the image for a new configuration
net_write_config() {
    [ -f "$1" ] && [ "$(cat "$1")" = "$2" ] && return 0
    mkdir -p "$(dirname "$1")" && printf '%s\n' "$2" > "$1"
}
