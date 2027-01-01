#!/bin/bash -e
# The shell that macOS programs find: language, children, scripts, signals.
set +e
[ "$1" = inner ] && { echo "$0 $2 $#"; exit 5; }
checks=0 failures=0
is() { checks=$((checks+1)); [ "$2" = "$3" ] || { failures=$((failures+1)); echo "FAIL $1: '$2' is not '$3'"; }; }
is arithmetic "$((7*6-(3<<1)))" 36
is pipe "$(printf 'a\nb\n' | while read x; do printf '<%s>' "$x"; done)" '<a><b>'
is here "$(while read x; do printf '%s,' "$x"; done <<X
one
$((1+1))
X
)" 'one,2,'
case /usr/lib in /usr/*) x=yes;; *) x=no;; esac; is pattern $x yes
x=folder/file.txt; is cut "${x##*/} ${x%.*} ${#x}" 'file.txt folder/file 15'
is glob "$(cd /bin; echo s[h])" sh
is child "$(sh -c 'echo "$0 $1"; exit 3' name one; echo $?)" "name one
3"
is places "$(for s in /bin/sh /bin/bash /bin/zsh /usr/bin/sh; do [ -x $s ] && $s -c 'printf %s ok'; done)" okokokok
is login "$(echo 'exec "/bin/sh" -c "echo from input"' | /bin/bash -l)" 'from input'
is script "$("$0" inner 'two words'; echo $?)" "$0 two words 2
5"
is missing "$(/bin/no-such-program 2>/dev/null; echo $?)" 127
is background "$( (exit 4) & wait $!; echo $?)" 4
is named "$(sh -c 'exec -a other sh -c "echo \$0"') $(sh -c 'exec -- echo same')" 'other same'
is unnamed "$(sh -c 'exec -a other /bin/no-such-program' 2>&1 | grep -c no-such-program)" 1
me=$(id -un)
is session "$(login -fpq "$me" sh -c 'echo "$0 $1 $USER"' name one)" "name one $me"
is place "$(cd /System; login -flp "$me" pwd; cd /System; login -fp "$me" pwd)" "/System
$(cd; pwd -P)"
is stranger "$(login -f nobody-here echo in 2>/dev/null; echo $?)" 1
is unproven "$(login "$me" echo in 2>/dev/null; echo $?)" 1
is signal "$(sh -c 'kill -TERM $$'; echo $?)" 143
is trap "$(sh -c 'trap "echo caught" USR1; kill -USR1 $$; echo after')" 'caught
after'
f=${TMPDIR:-/tmp/}/mxe-shell.$$; echo first > "$f"; echo second >> "$f"; is file "$(while read x; do printf '%s ' $x; done < "$f")" 'first second '
: > "$f"
echo "shell: $checks checks, $failures failures"
[ $failures = 0 ]
