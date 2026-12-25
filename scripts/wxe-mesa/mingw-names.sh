# SPDX-License-Identifier: MIT
# Sourced by stage-nine.sh and stage-d3d11.sh.
# Debian and Ubuntu call the MinGW compiler with POSIX threads NAME-posix.
# Fedora and Arch have only this kind and call it NAME.

# posix_compiler NAME-posix : print the program that provides it
posix_compiler() {
    command -v "$1" && return
    local plain
    plain=$(command -v "${1%-posix}") || return
    [[ $("$plain" -v 2>&1) == *'Thread model: posix'* ]] && echo "$plain"
}

# link_posix_names DIRECTORY NAME-posix... : provide missing names through PATH
link_posix_names() {
    local bin=$1 name
    shift
    mkdir -p "$bin"
    bin=$(cd "$bin" && pwd)
    for name; do
        command -v "$name" >/dev/null || ln -sfn "$(posix_compiler "$name")" "$bin/$name"
    done
    export PATH=$PATH:$bin
}
