// Signatures of programs. anyOS does not check those of Apple: no program counts
// as signed. A program can only read what its own file says about it.
#include <CoreFoundation/CoreFoundation.h>
#include <mach-o/dyld.h>
#include <mach-o/loader.h>
#include <string.h>

enum { UNSIGNED = -67062, NO_PLACE = -50 };
enum { SIGNATURE_COMMAND = 0x1d, SUPER_BLOB = 0xfade0cc0, ENTITLEMENTS_BLOB = 0xfade7171 };

const CFStringRef kSecCodeInfoCertificates = CFSTR("certificates");
const CFStringRef kSecCodeInfoEntitlementsDict = CFSTR("entitlements-dict");
const CFStringRef kSecCodeInfoFlags = CFSTR("flags");
const CFStringRef kSecCodeInfoStatus = CFSTR("status");
const CFStringRef kSecCodeInfoUnique = CFSTR("unique");
const CFStringRef kSecGuestAttributeAudit = CFSTR("audit");

// What stands for the running program.
static const CFStringRef myself = CFSTR("the running program");

static uint32_t big(const uint8_t *p) { return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3]; }

// The signature in the memory of the program, which has the end of the file in it.
static const uint8_t *signature(size_t *size) {
    const struct mach_header_64 *h = (const void *)_dyld_get_image_header(0);
    if (!h) return NULL;
    const uint8_t *p = (const uint8_t *)(h + 1);
    const uint8_t *end_of_file = NULL;
    uint64_t start = 0, length = 0, at = 0;
    for (uint32_t i = 0; i < h->ncmds; i++) {
        const struct load_command *c = (const void *)p;
        if (c->cmd == LC_SEGMENT_64) {
            const struct segment_command_64 *s = (const void *)p;
            if (!strcmp(s->segname, "__LINKEDIT")) {
                end_of_file = (const uint8_t *)(s->vmaddr + (uint64_t)_dyld_get_image_vmaddr_slide(0));
                start = s->fileoff;
                length = s->filesize;
            }
        } else if (c->cmd == SIGNATURE_COMMAND) {
            at = ((const uint32_t *)p)[2];
            *size = ((const uint32_t *)p)[3];
        }
        p += c->cmdsize;
    }
    if (!end_of_file || at < start || *size < 12 || at - start > length || *size > length - (at - start)) return NULL;
    return end_of_file + (at - start);
}

// The rights that the file of the program asks for. Empty if it names none.
static CFDictionaryRef entitlements(void) {
    size_t size = 0;
    const uint8_t *s = signature(&size);
    if (s && big(s) == SUPER_BLOB) {
        const uint32_t count = big(s + 8);
        for (uint32_t i = 0; i < count && 20 + (size_t)i * 8 <= size; i++) {
            const uint32_t at = big(s + 16 + i * 8);
            if (at > size - 8 || big(s + at) != ENTITLEMENTS_BLOB) continue;
            const uint32_t length = big(s + at + 4);
            if (length < 8 || length > size - at) continue;
            CFDataRef text = CFDataCreate(NULL, s + at + 8, length - 8);
            CFPropertyListRef list = CFPropertyListCreateWithData(NULL, text, kCFPropertyListImmutable, NULL, NULL);
            CFRelease(text);
            if (list && CFGetTypeID(list) == CFDictionaryGetTypeID()) return list;
            if (list) CFRelease(list);
        }
    }
    return CFDictionaryCreate(NULL, NULL, NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
}

OSStatus SecCodeCopySelf(UInt32 f, CFTypeRef *out) {
    if (!out) return NO_PLACE;
    *out = CFRetain(myself);
    return 0;
}

OSStatus SecCodeCopySigningInformation(CFTypeRef c, UInt32 f, CFDictionaryRef *out) {
    if (!out) return NO_PLACE;
    *out = NULL;
    if (c != myself) return UNSIGNED;
    CFDictionaryRef rights = entitlements();
    *out = CFDictionaryCreate(NULL, (const void **)&kSecCodeInfoEntitlementsDict, (const void **)&rights, 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    CFRelease(rights);
    return 0;
}

OSStatus SecCodeCopyGuestWithAttributes(CFTypeRef host, CFDictionaryRef d, UInt32 f, CFTypeRef *out) {
    if (out) *out = NULL;
    return UNSIGNED;
}
OSStatus SecCodeCheckValidity(CFTypeRef c, UInt32 f, CFTypeRef r) { return UNSIGNED; }
OSStatus SecStaticCodeCheckValidity(CFTypeRef c, UInt32 f, CFTypeRef r) { return UNSIGNED; }

// The session in which the program runs. It has the desktop, as programs of the Mac start from there.
enum { WHOLE_SESSION = 0x186a5, HAS_DESKTOP = 0x10 };
OSStatus SessionGetInfo(UInt32 session, UInt32 *number, UInt32 *what) {
    if (number) *number = WHOLE_SESSION;
    if (what) *what = HAS_DESKTOP;
    return 0;
}
OSStatus SecCodeCopyStaticCode(CFTypeRef c, UInt32 f, CFTypeRef *out) { if (!c || !out) return NO_PLACE; *out = CFRetain(c); return 0; }
OSStatus SecCodeCopyDesignatedRequirement(CFTypeRef c, UInt32 f, CFTypeRef *out) { if (out) *out = NULL; return UNSIGNED; }
OSStatus SecRequirementCreateWithData(CFDataRef d, UInt32 f, CFTypeRef *out) { if (out) *out = NULL; return UNSIGNED; }
OSStatus SecRequirementCopyData(CFTypeRef r, UInt32 f, CFDataRef *out) { if (out) *out = NULL; return UNSIGNED; }
OSStatus SecRequirementCopyString(CFTypeRef r, UInt32 f, CFStringRef *out) { if (out) *out = NULL; return UNSIGNED; }
