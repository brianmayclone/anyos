# Folders and documents

> Moved from the project notes on 2026-12-29 without changes to the text below. New folders may be missing, the source tree is authoritative.

## Project Structure

### Kernel
- `kernel/` -- Rust x86-64 kernel with no_std

### Libraries
- `libs/stdlib/` -- anyos_std: Core no_std standard library (Vec, String, HashMap, fs, process, args)
- `libs/dynlink/` -- Dynamic library loading (dl_open, dl_sym)
- `libs/libanyui/` -- Server-side GUI framework (runs in compositor process)
- `libs/libanyui_client/` -- Client-side GUI wrapper (user apps link against this)
- `libs/libcompositor/` / `libs/libcompositor_client/` -- Low-level compositor protocol
- `libs/libfont/` / `libs/libfont_client/` -- Font rendering (TTF parsing, glyph rasterization; fonts served via fontd SHM)
- `libs/libini/` / `libs/libini_client/` -- INI/conf file parser
- `libs/libimage/` / `libs/libimage_client/` -- Image decoding (BMP, PNG, JPEG, GIF, ICO)
- `libs/librender/` / `libs/librender_client/` -- 2D rendering primitives
- `libs/libdb/` / `libs/libdb_client/` -- Key-value database
- `libs/libassist/` -- Remote Driver Assistance: tickets, sealed connection and messages (shared by `apps/driverassist` and `tools/assistdesk`)
- `libs/libanypkg/` -- Signed packages with one application (format, publishers, installation)
- `libs/libprep/` -- Preparing an installer of anyOS: releases, Windows drivers, ISO images (shared by `tools/preptool` and `apps/installprep`)
- `libs/libzip/` / `libs/libzip_client/` -- ZIP/TAR/GZIP archive handling
- `libs/libhttp/` / `libs/libhttp_client/` -- HTTP client/server
- `libs/libsvg/` / `libs/libsvg_client/` -- SVG rasterizer
- `libs/libjs/` -- JavaScript engine
- `libs/libregex/` -- The regular expressions of libjs alone, for programs and libraries without JavaScript
- `libs/libwasm/` -- WebAssembly: checks modules and runs them, interpreted and as machine code
- `libs/libmachine/` -- x86-64 assembler and executable memory (shared by libjs and libwasm)
- `libs/libwebwire/` -- Messages between programs and the service for web pages
- `libs/libwebpage/` -- The pages of one connection to that service
- `libs/libfasttext/` -- Length, search and comparison of C strings, sixteen bytes at a time (C, used by MXE)
- `libs/libraster/` -- Turns outlines into rows of coverage (C, used by MXE)
- `libs/libwebview/` -- HTML/CSS/JS rendering engine
- `libs/libtpm/` -- TPM 2.0 security chip in software, for virtual machines
- `libs/libm/` / `libs/libm_client/` -- Hardware-accelerated math (SSE2 + x87 FPU)
- `libs/libgl/` / `libs/libgl_client/` -- OpenGL ES 2.0 3D engine
- `libs/libcorevm/` / `libs/libcorevm_client/` -- CoreVM x86 virtual machine engine
- `libs/libsearch/` -- Index for the search for files (format, words, queries)
- `libs/anyrc/` -- Rust compiler library (lexer, parser, HIR, MIR, codegen, linker)
- `libs/libheap/` -- Heap allocator
- `libs/libsyscall/` -- Low-level syscall interface
- `libs/libunwind/` -- Stack unwinding support
- `libs/libc/` / `libs/libc64/` -- C standard library (32-bit and 64-bit)
- `libs/libcxx/` / `libs/libcxxabi/` -- C++20 standard library
- `libs/uisys/` / `libs/uisys_client/` -- Legacy UI system (deprecated, use libanyui_client)

### CLI Programs (`bin/`)
- Standard Unix-like tools: ls, cat, cp, mv, rm, mkdir, grep, find, head, tail, sort, tar, gzip, zip, unzip, etc.
- Network tools: ping, ssh, scp, wget, ftp, ftpd, curl, dhcp, dns, ifconfig, arp, netstat, vncd, httpd, openvpn
- System: ps, top, htop, mount (`-t fat|exfat|iso9660|smb`), umount, sysinfo, dmesg, neofetch, kill, killall
- Editors: nano, vi, nvi, sed, awk
- Package manager: ami, apkg
- Version control: git
- Dev tools: cc (TCC), nasm, make, jscript, anyrc (Rust compiler), acargo (Rust build system)
- VM: vmd (CoreVM daemon), vmctl (AI-friendly CoreVM CLI controller)

### GUI Applications (`apps/`)
- `calendar/` -- Calendar (Day/Week/Month/Agenda, drag-to-create/move/resize, CalDAV + ICS sync; see `docs/calendar.md`)
- `anycode/` -- Code editor (VSCode-like, reference anyui app)
- `anymail/` -- Email client (IMAP/SMTP, address book, autocomplete)
- `anyzilla/` -- FTP client (FileZilla-like, dual-pane, PASV transfers)
- `diff/` -- Diff/merge tool (Meld-like, syntax highlighting, themes)
- `paint/` -- Paint application (Canvas-based)
- `notepad/` -- Simple text editor
- `calc/` -- Calculator
- `clock/` -- Clock widget
- `imgview/` -- Image viewer
- `iconview/` -- Icon viewer
- `fontviewer/` -- Font browser
- `minesweeper/` -- Minesweeper game
- `solitaire/`, `sudoku/` -- Card and number games, with `libs/libgamekit`
- `surf/` -- Web browser
- `videoplayer/` -- Video player
- `diagnostics/` -- System diagnostics
- `screenshot/` -- Screenshot tool
- `clipman/` -- Clipboard history manager (timer-polled, JSON-persistent per user)
- `mdview/` -- Markdown viewer
- `store/` -- App Store
- `anybench/` -- Benchmarking tool
- `gldemo/` -- OpenGL ES 2.0 demo
- `ftp-settings/` -- FTP server settings
- `vnc-settings/` -- VNC server settings
- `webmanager/` -- Web manager
- `demo_anyui/` -- anyui widget demo/showcase
- `button_demo/` -- Button demo
- `driverassist/` -- Remote Driver Assistance: shows a developer the devices of this computer, with a ticket (only with `ANYOS_DRIVER_ASSISTANCE`)
- `installprep/` -- Install-Preparation: adds drivers to the anyOS installer (offered as a package, not in the image)

## Documentation
- `docs/anyui-api.md` -- anyui widget library reference (controls, events, layout, dialogs, icons)
- `docs/syscalls.md` -- Kernel syscall reference
- `docs/stdlib-api.md` -- anyos_std library reference
- `docs/architecture.md` -- System architecture overview
- `docs/services.md` -- System services documentation
- `docs/packages.md` -- Signed packages (.anypkg): format, making, installing
- `docs/remote-driver-assistance.md` -- Remote Driver Assistance: visits, security, relay, desk
- `docs/hardware-lab.md` -- Tests on rented or own computers with real graphics cards (`scripts/lab`): run, limit of cost, end
- `docs/hardware-tests.md` -- What anyOS did on real devices, also failures (generated from `hardware-tests.json`)
- `docs/ami.md` -- Package manager / system info daemon documentation
- `docs/libc-api.md` -- C library reference (32-bit)
- `docs/libcxx-api.md` -- 64-bit C (libc64) and C++20 (libcxx) standard library reference
- `docs/libcompositor-api.md` -- Compositor protocol reference
- `docs/libfont-api.md` -- Font rendering API (includes fontd architecture)
- `docs/libini-api.md` -- INI/conf file parser API
- `docs/libimage-api.md` -- Image decoding API
- `docs/dock.md` -- Dock: grouping of instances, fan, settings, structure
- `docs/icons.md` -- Icon design rules, SVG catalogue and generator
- `docs/librender-api.md` -- 2D rendering API
- `docs/libdb-api.md` -- Key-value database API
- `docs/libzip-api.md` -- ZIP/TAR/GZIP archive API
- `docs/libpdf-api.md` -- Pages of PDF files as drawing commands
- `docs/libsvg-api.md` -- SVG rasterizer API
- `docs/libjs-api.md` -- JavaScript engine API
- `docs/libwebview-api.md` -- HTML/CSS/JS rendering engine API
- `docs/graphics-api.md` -- One interface for 3D, 2D and compute, kernel calls and renderers
- `docs/libwasm.md` -- WebAssembly engine: use, structure, limits
- `docs/web-view.md` -- Web pages inside Android and Mac programs (work in progress)
- `docs/libtpm.md` -- Security chip (TPM 2.0) for virtual machines
- `docs/libgl-api.md` -- OpenGL ES 2.0 3D engine API
- `docs/libm-api.md` -- Hardware-accelerated math API
- `docs/corevm-api.md` -- CoreVM x86 virtual machine API
- `docs/vmctl.md` -- vmctl CLI tool reference (AI-friendly VM controller)
- `docs/uisys-api.md` -- Legacy UI system (deprecated)
