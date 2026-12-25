#!/bin/bash
# The command line tools that macOS programs start by name.
checks=0 failures=0
is() { checks=$((checks+1)); [ "$2" = "$3" ] || { failures=$((failures+1)); echo "FAIL $1: '$2' is not '$3'"; }; }
PATH=/usr/bin:/bin
d=${TMPDIR:-/tmp/}/mxe-tools.$$; /bin/mkdir -p "$d/in/deep" || exit 1; cd "$d" || exit 1
echo hello > in/a; printf 'b\nc\na\n' > in/deep/b
is place "$(which tar) $(which mkdir)" "/usr/bin/tar /usr/bin/mkdir"
is sort "$(sort in/deep/b | tr '\n' ' ')" 'a b c '
is sed "$(echo abc123 | sed -E 's/([a-z]+)([0-9]+)/\2\1/')" 123abc
is grep "$(printf 'x.y\nxzy\n' | grep -c 'x\.y')" 1
is extended "$(printf 'fo\nfoo\nbar\n' | grep -E 'fo{2}|bar' | wc -l | tr -d ' ')" 2
is find "$(find in -name b)" in/deep/b
is awk "$(awk 'BEGIN { print 2^10 }')" 1024
is xargs "$(echo 1 2 3 | xargs -n1 echo n | tr '\n' ' ')" 'n 1 n 2 n 3 '
is environment "$(env MXE=yes printenv MXE)" yes
is system "$(uname -s)" Darwin
/usr/bin/tar -czf x.tgz in; is packed "$?" 0
mkdir out; /usr/bin/tar -xzmkC out --strip-components 1 --disable-copyfile --exclude '._*' < x.tgz; is unpacked "$?" 0
is contents "$(cat out/a out/deep/b | tr '\n' ' ')" 'hello b c a '
# Two bzip2 streams in one file, "one" and "two".
is streams "$(printf %s 425a68393141592653597813c082000001c10000100201a000219a68334d0cbc5dc914e14241e04f0208425a68393141592653592eb71ad700000141800010000084802000219a68334d073c5dc914e14240badc6b5c | xxd -r -p | bzcat | tr "\n" " ")" "one two "
bunzip2 -c < /dev/null 2> /dev/null; is "nothing for bunzip2" "$?" 1
is bzip2 "$(tar -cjf - in | tar -xjOf - in/a)" hello
cp -r in copy; diff -r in copy; is copied "$?" 0
rm -r copy; is removed "$([ -e copy ]; echo $?)" 1
cd /; rm -r "$d"
echo "tools: $checks checks, $failures failures"
