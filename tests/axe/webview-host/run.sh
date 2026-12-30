#!/bin/bash
# Keep Android stand-ins outside the APK source directory.
set -eu
cd "$(dirname "$0")"
root=$(cd ../../.. && pwd)
jar=${AXE_FRAMEWORK_STUBS:-$root/build/axe-host/framework-stubs.jar}
classes=$(mktemp -d)
trap 'rm -rf "$classes"' EXIT
javac -proc:none -cp "$jar" -d "$classes" ./*.java \
    "$root/bin/axe/runtime/java/org/anyos/axe/"{WebPage,WebFailure,web/Text}.java
timeout 15 java -cp "$classes:$jar" org.anyos.axe.WebFailureTest
export AXE_WEB=queued
for probe in Queued Pictures Rejected DecodeHtml Titles PageScroll Finished Texts; do
    timeout 15 java -cp "$classes:$jar" "$probe"
done
for mode in late static twice picture; do
    timeout 15 java -cp "$classes:$jar" Rejected "$mode"
done
for mode in eof close result; do
    timeout 15 java -cp "$classes:$jar" Pending "$mode"
done
