# What anyOS Studio shows of the output of Gradle. It tells every mistake twice
# and adds advice. The places get the usual form of "file:line: error: text".
/^$/{
$b
N
/^\n\(FAILURE: \|\* Try:$\|[0-9]* tests\{0,1\} completed, \)/D
P
D
}
/^FAILURE: /{
N
d
}
/^BUILD FAILED/d
# The SDK of Android tells how it was found.
/^[^A-Za-z]*Loading local repository\.\.\./d
/^Info: \(Parsing legacy package\|Exception while marshalling\|SDK Manager found\)/d
/^[=-]\{20,\}$/d
/^[0-9]*: Task failed with an exception\.$/d
/^[0-9]* tests\{0,1\} completed, /d
/^\* Try:$/,/^\(BUILD FAILED.*\|=\{20,\}\)$/d
s/^e: file:\/\/\(\/.*:[0-9][0-9]*:[0-9][0-9]*\):\{0,1\} /\1: error: /
s/^\( *at \)app\/\//\1/
/^\* Where:$/{
N
N
N
N
N
/\nScript compilation error:/bskip
/\nScript compilation failed\n/bscript
s/^\* Where:\n[^\n]* file .\([^\n]*\). line: \([0-9]*\)\n\n\* What went wrong:\n[^\n]*\n> /\1:\2: error: /
}
/^\* What went wrong:$/{
N
N
/\n> \(Compilation failed; see\|There were failing tests\)/bskip
s/^[^\n]*\n//
s/ (registered by [^)\n]*)//
}
b
# Passes over everything up to the end of this mistake.
:skip
$d
N
/\n\(BUILD FAILED[^\n]*\|=\{20,\}\)$/!bskip
d
:script
$b
N
/\n\(BUILD FAILED[^\n]*\|=\{20,\}\)$/!bscript
s/.*\n[^\n]* file .\([^\n]*\).: [0-9]*: \([^\n]*\) @ line \([0-9]*\), column \([0-9]*\)\..*/\1:\3:\4: error: \2/
