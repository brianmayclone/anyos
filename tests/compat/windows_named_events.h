// SPDX-License-Identifier: MIT
// Include after the common SDDL probe for TestSecurityAttributes.
#pragma once
#define EVENT_API __declspec(dllimport) uintptr_t __stdcall
EVENT_API CreateEventW(void *, int, int, const uint16_t *);
EVENT_API CreateEventA(void *, int, int, const char *);
EVENT_API CreateEventExA(void *, const char *, unsigned, unsigned);
EVENT_API OpenEventA(unsigned, int, const char *);
EVENT_API OpenEventW(unsigned, int, const uint16_t *);
#undef EVENT_API

#ifdef _WIN64
__declspec(dllimport) int GetAclInformation(void *, unsigned *, unsigned, unsigned);
__declspec(dllimport) int AddAce(void *, unsigned, unsigned, const void *, unsigned);
__declspec(dllimport) unsigned SetEntriesInAclW(unsigned, const void *, void *, unsigned **);
__declspec(dllimport) int GetSecurityDescriptorOwner(void *, void **, int *);
__declspec(dllimport) int GetSecurityDescriptorGroup(void *, void **, int *);
__declspec(dllimport) int GetSecurityDescriptorSacl(void *, int *, void **, int *);
__declspec(dllimport) int GetSecurityDescriptorDacl(void *, int *, void **, int *);
#endif

static int test_named_events(void) {
    static const uint16_t name[] = L"WxeRestrictedEvent";
    const unsigned sync = 0x100000, change = 2, full = 0x1f0003;
    if (OpenEventW(sync, 0, name) || GetLastError() != 2 ||
#ifdef _WIN64
        OpenEventW(sync, 1, name) || GetLastError() != 2 ||
#else
        OpenEventW(sync, 1, name) || GetLastError() != 50 ||
#endif
        CreateEventExA(NULL, "Global\\", 0, full) || GetLastError() != 123)
        return 2321;
    // An empty name is no name: two objects, and nothing to open.
    uintptr_t one = CreateEventExW(NULL, L"", 1, full), two = CreateEventExA(NULL, "", 1, full);
    if (!one || !two || GetLastError() == 183 || !SetEvent(one) || WaitForSingleObject(two, 0) != 258 ||
        WaitForSingleObject(one, 0) || !CloseHandle(one) || !CloseHandle(two) ||
        OpenEventW(sync, 0, L"") || GetLastError() != 123)
        return 2320;

    TestSecurityAttributes sa;
    sa.length = sizeof sa;
    sa.inherit = 0;
    // The guest runs under a logged-in desktop. An AU-only event can be
    // reopened but an explicit AU deny must still precede an Everyone allow.
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(A;;GA;;;AU)", 1, &sa.descriptor, NULL))
        return 2340;
    uintptr_t owner_au = CreateEventExW(&sa, L"WxeAUEvent", 1, full);
    if (!owner_au || LocalFree(sa.descriptor))
        return 2341;
    uintptr_t again = CreateEventExW(NULL, L"WxeAUEvent", 1, full);
    if (!again || GetLastError() != 183 || !SetEvent(again) ||
        WaitForSingleObject(owner_au, 0) || !CloseHandle(again) || !CloseHandle(owner_au))
        return 2342;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(D;;0x2;;;AU)(A;;GA;;;WD)", 1, &sa.descriptor, NULL))
        return 2343;
    owner_au = CreateEventExW(&sa, L"WxeAUDeny", 1, full);
    if (!owner_au || LocalFree(sa.descriptor) ||
        OpenEventW(change, 0, L"WxeAUDeny") || GetLastError() != 5 || !CloseHandle(owner_au))
        return 2344;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(D;;0x2;;;WD)(A;OI;GX;;;WD)", 1, &sa.descriptor, NULL))
        return 2322;
    // Use the same ACL in a native-width absolute SECURITY_DESCRIPTOR.
    // The kernel must copy it before the backing allocation is released.
    void *relative = sa.descriptor;
    struct {
        unsigned char revision, reserved;
        unsigned short control;
        void *owner, *group, *sacl, *dacl;
    } absolute;
    // Keep the freestanding fixture independent of compiler-emitted memset.
    absolute.revision = 1;
    absolute.reserved = 0;
    absolute.control = 0;
    absolute.owner = absolute.group = absolute.sacl = NULL;
    static const uint16_t absolute_name[] = L"WxeAbsoluteEvent";
    absolute.dacl = (unsigned char *)relative + ((unsigned *)relative)[4];
    sa.descriptor = &absolute;
    if (CreateEventExW(&sa, absolute_name, 1, full) || GetLastError() != 1338)
        return 2329;
    absolute.control = 4;
#ifdef _WIN64
    void *field;
    int present, inferred;
    if (!GetSecurityDescriptorDacl(relative, &present, &field, &inferred) ||
        !present || field != absolute.dacl || inferred ||
        !GetSecurityDescriptorDacl(&absolute, &present, &field, &inferred) ||
        !present || field != absolute.dacl || inferred ||
        !GetSecurityDescriptorSacl(&absolute, &present, &field, &inferred) || present)
        return 2345;
    unsigned sid[] = {0x101, 0x01000000, 0};
    absolute.owner = absolute.group = sid;
    if (!GetSecurityDescriptorOwner(&absolute, &field, &inferred) || field != sid || inferred ||
        !GetSecurityDescriptorGroup(&absolute, &field, &inferred) || field != sid || inferred)
        return 2346;
    struct Entry {
        unsigned mask, mode, flags;
        void *multiple;
        unsigned operation, form, type;
        void *sid;
    } entries[2];
    for (unsigned i = 0; i < 2; ++i) {
        entries[i].mask = i + 1;
        entries[i].mode = i ? 3 : 1;
        entries[i].flags = i ? 0 : 3;
        entries[i].multiple = NULL;
        entries[i].operation = entries[i].form = 0;
        entries[i].type = 5;
        entries[i].sid = sid;
    }
    unsigned *list = NULL, info[3], acl[12];
    acl[0] = 0x300002;
    acl[1] = 0;
    if (SetEntriesInAclW(2, entries, NULL, &list) || !list ||
        !GetAclInformation(list, info, sizeof info, 2) ||
        info[0] != 2 || info[1] != 48 || info[2] ||
        list[2] != 0x140001 || list[3] != 2 || list[7] != 0x140300 || list[8] != 1)
        return 2348;
    if (AddAce(acl, 2, 0, list + 2, 39) || GetLastError() != 87 || acl[1] ||
        !AddAce(acl, 2, 0, list + 2, 40) || acl[1] != 2 || acl[8] != 1 ||
        LocalFree(list))
        return 2349;
    absolute.owner = absolute.group = NULL;
    unsigned malformed[] = {0x80040001, 0, 0, 0, 8};
    if (GetSecurityDescriptorDacl(malformed, &present, &field, &inferred) || GetLastError() != 1338)
        return 2347;
#endif
    uintptr_t named = CreateEventExW(&sa, absolute_name, 1, full);
    absolute.dacl = NULL;
    sa.descriptor = relative;
    uintptr_t owner = CreateEventExW(&sa, name, 1, full);
    if (!owner || LocalFree(sa.descriptor) ||
        CreateMutexW(NULL, 0, name) || GetLastError() != 6 ||
        CreateEventA(NULL, 0, 1, "WxeRestrictedEvent") || GetLastError() != 5 ||
        OpenEventW(change, 0, name) || GetLastError() != 5)
        return 2323;
    uintptr_t wait_only = OpenEventW(sync, 0, absolute_name);
    if (!named || !wait_only || OpenEventW(change, 0, absolute_name) || GetLastError() != 5 ||
        !SetEvent(named) || WaitForSingleObject(wait_only, 0) || !CloseHandle(wait_only) ||
        !CloseHandle(named))
        return 2330;
    // Reopening a manual event with different flags must not change its
    // signal state or reset mode. Wait-only handles cannot change either.
    uintptr_t reader = OpenEventA(sync, 0, "Local\\WxeRestrictedEvent");
    uintptr_t copy = CreateEventExA(NULL, "WxeRestrictedEvent", 2, sync);
    if (!reader || !copy || GetLastError() != 183 ||
        WaitForSingleObject(copy, 0) != 258 || SetEvent(reader) || GetLastError() != 5 ||
        !SetEvent(owner) || WaitForSingleObject(reader, 0) || WaitForSingleObject(copy, 0) ||
        ResetEvent(copy) || GetLastError() != 5 || !ResetEvent(owner) ||
        WaitForSingleObject(reader, 0) != 258)
        return 2324;
#ifdef _WIN64
    uintptr_t self = GetCurrentProcess(), reduced = 0, out = 0;
    if (!DuplicateHandle(self, owner, self, &reduced, change, 0, 0) ||
        DuplicateHandle(self, reduced, self, &out, sync, 0, 0) || GetLastError() != 5 ||
        !SetEvent(reduced) || WaitForSingleObject(reader, 0) ||
        WaitForSingleObject(reduced, 0) != UINT32_MAX || GetLastError() != 5 || !CloseHandle(reduced))
        return 2325;
#endif
    if (!CloseHandle(owner) || !CloseHandle(copy) || !CloseHandle(reader) ||
        OpenEventW(sync, 0, name) || GetLastError() != 2)
        return 2326;

    owner = CreateMutexW(NULL, 0, name);
    if (!owner || CreateEventW(NULL, 0, 0, name) || GetLastError() != 6 || !CloseHandle(owner))
        return 2327;
    owner = CreateEventW(NULL, 0, 1, name);
    reader = OpenEventW(sync, 0, name);
    uintptr_t writer = OpenEventA(change, 0, "WxeRestrictedEvent");
    if (!owner || !writer || !reader || WaitForSingleObject(reader, 0) ||
        WaitForSingleObject(owner, 0) != 258 || !SetEvent(writer) ||
        WaitForSingleObject(writer, 0) != UINT32_MAX || GetLastError() != 5 ||
        WaitForSingleObject(reader, 0) || !CloseHandle(owner) || !CloseHandle(reader) || !CloseHandle(writer))
        return 2328;
    return 0;
}
