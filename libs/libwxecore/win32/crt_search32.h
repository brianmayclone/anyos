// SPDX-License-Identifier: MIT
// PE32 CRT searches share the Win32 cursor. The Win64 CRT cursor tag does
// not fit in intptr_t here. All four records have 64-bit time fields.
int *_errno(void);

static int search_error(u32 code) {
    switch (code) {
    case 2: case 3: case 18: *_errno() = 2; break;
    case 4: *_errno() = 24; break;
    case 5: *_errno() = 13; break;
    case 8: *_errno() = 12; break;
    default: *_errno() = 22; break;
    }
    SetLastError(code);
    return -1;
}

static int64_t search_time(const u32 *pair) {
    uint64_t ticks = ((uint64_t)pair[1] << 32) | pair[0];
    if (!ticks) return -1;
    return (int64_t)(ticks / 10000000) - 11644473600LL;
}

// The time fields start at byte 8. The 64i32 variants put the name
// immediately after the low size DWORD, four bytes before the 64 variants.
static void search_record(void *out, const u32 *fields, const void *name, int wide, int small) {
    u32 attrs = fields[0] & 0x37; // readonly, hidden, system, directory, archive
    int64_t times[3] = {search_time(fields + 1), search_time(fields + 3), search_time(fields + 5)};
    uint64_t size = ((uint64_t)fields[7] << 32) | fields[8];
    u8 *record = out;
    __builtin_memcpy(record, &attrs, 4);
    __builtin_memcpy(record + 8, times, sizeof times);
    __builtin_memcpy(record + 32, &size, small ? 4 : 8);
    __builtin_memcpy(record + (small ? 36 : 40), name, wide ? 520 : 260);
}

static intptr_t search_step(const void *pattern, intptr_t cursor, void *out, int wide, int small) {
    if (!out) return search_error(87);
    if (wide) {
        FindDataW data;
        if (pattern) {
            cursor = FindFirstFileW(pattern, &data);
            if (cursor == -1) return search_error(GetLastError());
        } else if (!FindNextFileW(cursor, &data)) return search_error(GetLastError());
        search_record(out, data.fields, data.name, 1, small);
    } else {
        FindDataA data;
        if (pattern) {
            cursor = FindFirstFileA(pattern, &data);
            if (cursor == -1) return search_error(GetLastError());
        } else if (!FindNextFileA(cursor, &data)) return search_error(GetLastError());
        search_record(out, data.fields, data.name, 0, small);
    }
    return pattern ? cursor : 0;
}

#define CRT_SEARCH(first, next, type, wide, small)                                      \
    CRT intptr_t first(const type *pattern, void *out) {                                \
        return pattern ? search_step(pattern, 0, out, wide, small) : search_error(87);  \
    }                                                                                  \
    CRT int next(intptr_t cursor, void *out) {                                         \
        return search_step(NULL, cursor, out, wide, small);                            \
    }
CRT_SEARCH(_findfirst64, _findnext64, char, 0, 0)
CRT_SEARCH(_wfindfirst64, _wfindnext64, u16, 1, 0)
CRT_SEARCH(_findfirst64i32, _findnext64i32, char, 0, 1)
CRT_SEARCH(_wfindfirst64i32, _wfindnext64i32, u16, 1, 1)
#undef CRT_SEARCH

CRT int _findclose(intptr_t cursor) {
    return FindClose(cursor) ? 0 : search_error(GetLastError());
}
