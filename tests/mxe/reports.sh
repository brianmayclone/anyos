#!/bin/sh
# One of two runs of Broken.app ended by a fault. It left a report, the other one did not.
set -- /Users/*/Library/Logs/DiagnosticReports/Broken-*.txt
failures=0
expect() { "$@" > /dev/null 2>&1 || { failures=$((failures + 1)); echo "FAIL $*"; }; }
expect [ $# = 1 ]
expect grep -q 'the program ended itself' "$1"
expect grep -q 'objc' "$1"
echo "reports: 3 checks, $failures failures"
