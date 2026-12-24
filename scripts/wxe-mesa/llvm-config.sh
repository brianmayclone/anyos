#!/bin/sh
# SPDX-License-Identifier: MIT
# Answers Mesa's questions about the static LLVM for Windows. Its own
# llvm-config is a Windows program, which the build machine cannot run.
root=$(cd "$(dirname "$0")/.." && pwd)
for question; do
    case $question in
        --version) echo 19.1.7 ;;
        --prefix) echo "$root" ;;
        --bindir) echo "$root/bin" ;;
        --includedir) echo "$root/include" ;;
        --libdir) echo "$root/lib" ;;
        --cppflags | --cflags | --cxxflags)
            echo "-I$root/include -D__STDC_CONSTANT_MACROS -D__STDC_FORMAT_MACROS -D__STDC_LIMIT_MACROS" ;;
        --ldflags) echo "-L$root/lib" ;;
        --has-rtti) echo NO ;;
        --shared-mode) echo static ;;
        --targets-built) echo X86 ;;
        --components) echo "all-targets analysis asmparser asmprinter binaryformat bitreader bitstreamreader bitwriter codegen core coroutines debuginfodwarf engine executionengine globalisel instcombine instrumentation interpreter ipo irreader jitlink linker lto mc mcdisassembler mcjit mcparser native nativecodegen object orcjit passes profiledata runtimedyld scalaropts selectiondag support target targetparser transformutils vectorize x86 x86asmparser x86codegen x86desc x86disassembler x86info" ;;
        --system-libs) echo "-lpsapi -lshell32 -lole32 -luuid -ladvapi32 -lws2_32 -lntdll" ;;
        --libs | --libfiles)
            echo "-Wl,--start-group $(cd "$root/lib" && ls libLLVM*.a | sed 's/^lib/-l/;s/\.a$//' | tr '\n' ' ')-Wl,--end-group" ;;
    esac
done
