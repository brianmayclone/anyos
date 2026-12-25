#!/bin/sh
# Builds programs and tests of a Go module. LXE splits commands at spaces, so
# options of several words stand here. The debugger needs all variables of the
# module's own packages.
debug='-gcflags=./...=-N -l'
case "$1" in
debug) exec go build "$debug" -o bin/ ./... ;;
release) exec go build -o bin/ ./... ;;
test) exec go test -c "$debug" -o bin/debug.test "$2" ;;
esac
echo "go-tool.sh: unknown task $1" >&2
exit 2
