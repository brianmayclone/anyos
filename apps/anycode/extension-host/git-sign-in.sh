#!/bin/sh
# git-sign-in.sh SERVER ARGUMENTS...
#
# Runs Git and signs in to SERVER, such as https://example.org. The name and
# the password come over the input, one line each, once for every connection.
# So they are in no argument, no variable and no file. Another server, to
# which a repository may lead, does not get them.
if [ "$1" = answer ]; then
    [ "$2" = get ] || exit 0
    protocol= host=
    while IFS='=' read -r key value && [ -n "$key" ]; do
        case $key in
            protocol) protocol=$value ;;
            host) host=$value ;;
        esac
    done
    [ "$protocol://$host" = "$ANYCODE_SERVER" ] || exit 0
    IFS= read -r name <&3 && IFS= read -r password <&3 || exit 0
    printf 'username=%s\npassword=%s\n' "$name" "$password"
    exit 0
fi
ANYCODE_SERVER=$1
ANYCODE_SCRIPT=$0
export ANYCODE_SERVER ANYCODE_SCRIPT
shift
exec 3<&0 </dev/null
# The empty one keeps other helpers from storing the password.
GIT_TERMINAL_PROMPT=0 exec git --no-pager -c color.ui=never -c core.askPass= -c credential.helper= \
    -c credential.helper='!f() { sh "$ANYCODE_SCRIPT" answer "$1"; }; f' "$@"
