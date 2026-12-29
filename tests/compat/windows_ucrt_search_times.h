// SPDX-License-Identifier: MIT
// Use a disposable C:\enum with only a.dat and b.dat matching *.dat.
I Handle __stdcall CreateFileW(const W *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
I int __stdcall SetFileTime(Handle, const uint64_t *, const uint64_t *, const uint64_t *);
I int __stdcall CloseHandle(Handle);
I Handle __stdcall FindFirstFileW(const W *, void *);
I int __stdcall FindClose(Handle);

static const int64_t seconds[] = {946684800, 1709251198};
static const W *paths[] = {L"C:\\enum\\a.dat", L"C:\\enum\\b.dat", L"C:\\enum\\*.dat"};
static const char *names[] = {"C:\\enum\\a.dat", "C:\\enum\\b.dat", "C:\\enum\\*.dat"};

static void control(unsigned i) {
    uint64_t ticks = (seconds[i] + 11644473600LL) * 10000000ULL;
    Handle file = CreateFileW(paths[i], 0x40000000, 0, 0, 3, 0, 0);
    CHECK(file != -1);
    CHECK(SetFileTime(file, 0, 0, &ticks));
    CHECK(CloseHandle(file));
    for (unsigned wildcard = 0; wildcard < 2; ++wildcard) {
        const W *pattern = wildcard ? (i ? L"C:\\enum\\b.*" : L"C:\\enum\\a.*") : paths[i];
        unsigned data[148];
        Handle h = FindFirstFileW(pattern, data);
        CHECK(h != -1);
        CHECK((((uint64_t)data[6] << 32) | data[5]) == ticks);
        CHECK(FindClose(h));
    }
}

// One bit per layout for exact names, four more for wildcard searches.
// A set bit requires the missing write time on every record in that group.
static unsigned missing(unsigned variant, unsigned *index) {
    unsigned offset = variant < 2 ? 40 : 36;
    const unsigned char *name = (const unsigned char *)record + offset;
    *index = name[0] - 'a';
    CHECK(*index < 2);
    const char *expected = *index ? "b.dat" : "a.dat";
    for (unsigned k = 0; k < 6; ++k) {
        CHECK(name[k * (variant % 2 + 1)] == expected[k]);
        if (variant % 2) CHECK(!name[k * 2 + 1]);
    }
    CHECK(record[3] == UINT64_MAX || record[3] == (uint64_t)seconds[*index]);
    return record[3] == UINT64_MAX;
}

void mainCRTStartup(void) {
    control(0);
    control(1);
    unsigned mask = 0;
    Next next[] = {_findnext64, _wfindnext64, _findnext64i32, _wfindnext64i32};
    for (unsigned v = 0; v < 4; ++v) {
        for (unsigned i = 0; i < 3; ++i) {
            Handle h;
            record[3] = 0;
            switch (v) {
            case 0: h = _findfirst64(names[i], record); break;
            case 1: h = _wfindfirst64(paths[i], record); break;
            case 2: h = _findfirst64i32(names[i], record); break;
            default: h = _wfindfirst64i32(paths[i], record); break;
            }
            CHECK(h != -1);
            unsigned index;
            unsigned absent = missing(v, &index);
            if (i < 2) {
                CHECK(index == i);
                if (i) CHECK(absent == ((mask >> v) & 1));
                mask |= absent << v;
            } else {
                unsigned other;
                record[3] = 0;
                CHECK(!next[v](h, record));
                CHECK(missing(v, &other) == absent && other != index);
                mask |= absent << (4 + v);
            }
            CHECK(next[v](h, record) == -1 && *_errno() == 2 && GetLastError() == 18);
            CHECK(!_findclose(h));
        }
    }
    ExitProcess(mask);
}
