# LLVM runtime libraries

Unmodified files of LLVM 21.1.8: libunwind, libc++abi, libc++ and the part of
LLVM libc that libc++ uses to read numbers. `system/mxe/libraries.py` builds
them for macOS programs. Files for other systems, tests and the frozen C++03
headers are left out. The license is in `LICENSE.TXT`.
