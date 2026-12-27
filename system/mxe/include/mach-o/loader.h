/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <mach/machine.h>
#include <mach/vm_types.h>
#include <stdint.h>
struct mach_header { uint32_t magic; int32_t cputype, cpusubtype; uint32_t filetype, ncmds, sizeofcmds, flags; };
struct mach_header_64 { uint32_t magic; int32_t cputype, cpusubtype; uint32_t filetype, ncmds, sizeofcmds, flags, reserved; };
#define MH_MAGIC 0xfeedface
#define MH_CIGAM 0xcefaedfe
#define MH_MAGIC_64 0xfeedfacf
#define MH_CIGAM_64 0xcffaedfe
#define MH_OBJECT 1
#define MH_EXECUTE 2
#define MH_CORE 4
#define MH_DYLIB 6
#define MH_DYLINKER 7
#define MH_BUNDLE 8
#define LC_REQ_DYLD 0x80000000
#define LC_SEGMENT 1
#define LC_SYMTAB 2
#define LC_DYSYMTAB 0xb
#define LC_LOAD_DYLIB 0xc
#define LC_ID_DYLIB 0xd
#define LC_LOAD_WEAK_DYLIB (0x18 | LC_REQ_DYLD)
#define LC_SEGMENT_64 0x19
#define LC_UUID 0x1b
#define LC_REEXPORT_DYLIB (0x1f | LC_REQ_DYLD)
#define SEG_PAGEZERO "__PAGEZERO"
#define SEG_TEXT "__TEXT"
#define SECT_TEXT "__text"
#define SEG_DATA "__DATA"
#define SEG_LINKEDIT "__LINKEDIT"
struct load_command { uint32_t cmd, cmdsize; };
union lc_str { uint32_t offset; };
/* Names of the file and their texts. */
struct symtab_command { uint32_t cmd, cmdsize, symoff, nsyms, stroff, strsize; };
/* Which of them are its own, exported or missing, and the table of the indirect ones. */
struct dysymtab_command {
    uint32_t cmd, cmdsize, ilocalsym, nlocalsym, iextdefsym, nextdefsym, iundefsym, nundefsym, tocoff, ntoc, modtaboff, nmodtab;
    uint32_t extrefsymoff, nextrefsyms, indirectsymoff, nindirectsyms, extreloff, nextrel, locreloff, nlocrel;
};
#define SECTION_TYPE 0xff
#define S_NON_LAZY_SYMBOL_POINTERS 6
#define S_LAZY_SYMBOL_POINTERS 7
struct dylib { union lc_str name; uint32_t timestamp, current_version, compatibility_version; };
struct dylib_command { uint32_t cmd, cmdsize; struct dylib dylib; };
struct uuid_command { uint32_t cmd, cmdsize; uint8_t uuid[16]; };
struct segment_command { uint32_t cmd, cmdsize; char segname[16]; uint32_t vmaddr, vmsize, fileoff, filesize; int32_t maxprot, initprot; uint32_t nsects, flags; };
struct segment_command_64 { uint32_t cmd, cmdsize; char segname[16]; uint64_t vmaddr, vmsize, fileoff, filesize; int32_t maxprot, initprot; uint32_t nsects, flags; };
struct section { char sectname[16], segname[16]; uint32_t addr, size, offset, align, reloff, nreloc, flags, reserved1, reserved2; };
struct section_64 { char sectname[16], segname[16]; uint64_t addr, size; uint32_t offset, align, reloff, nreloc, flags, reserved1, reserved2, reserved3; };
