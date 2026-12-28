# CoreFoundation

The CoreFoundation of [swift-corelibs-foundation](https://github.com/swiftlang/swift-corelibs-foundation),
commit `a8b50edda6d730571f491f5889bace2c6d4fece4`, folder `Sources/CoreFoundation`,
under the Apache License 2.0 with Runtime Library Exception (`LICENSE`).
Files for Windows, the build files and the module maps are left out.

MXE builds it for macOS programs, see `system/mxe/libraries.py`. It is
compiled as Objective-C, so that objects of CoreFoundation and Foundation can
replace each other. These files were changed; most changes are marked with
`MXE`:

- `CFArray.c`, `CFData.c`, `CFNumber.c`, `CFString.c`, `CFRuntime.c`: classes and messages
- `CFBundle.c`: finds the bundles of loaded frameworks
- `CFBundle_Locale.c`: a program appears in the language of the user
- `CFTimeZone.c`: zones from the data of ICU
- `CFStringEncodings.c`: file names keep their accents composed
- `CFLocaleKeys.c`: older names of constants
- `CFKnownLocations.c`: preferences in the home folder
- `CFRunLoop.c`: every callout has an autorelease pool, as on macOS
- `CFRunLoop.c`: a run with a time limit also ends when the clock shows exactly that time
- `CFRunLoop.c`, `CFSocketStream.c`, `CFStream.c`, `CFURLAccess.c`, `CFUtilities.c`: parts of macOS that MXE does not have
- `include/ForFoundationOnly.h`, `internalInclude/CFInternal.h`, `internalInclude/CFRuntime_Internal.h`

Parts that the open version leaves out, such as formatted strings, character
sets and Mach ports, are in `system/mxe/foundation`.
