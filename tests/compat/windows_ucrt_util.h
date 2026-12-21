// Exercise actual callback and size_t widths on PE32 and PE32+.
__declspec(dllimport) void qsort(void *, size_t, size_t, int (__cdecl *)(const void *, const void *));
__declspec(dllimport) char *strerror(int);
__declspec(dllimport) int strerror_s(char *, size_t, int);
__declspec(dllimport) unsigned _statusfp(void);
__declspec(dllimport) unsigned _clearfp(void);
__declspec(dllimport) int64_t _time64(int64_t *);
__declspec(dllimport) int *_errno(void);

static int __cdecl compare_key(const void *a, const void *b) {
    return *(const unsigned char *)a - *(const unsigned char *)b;
}
#ifdef _WIN64
static int test_time_names(uintptr_t crt) {
    static const char *names[] = {"_Getdays", "_W_Getdays", "_Getmonths", "_W_Getmonths",
                                  "_Gettnames", "_W_Gettnames"};
    static const char *expect[] = {
        ":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday",
        ":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August"
        ":Sep:September:Oct:October:Nov:November:Dec:December"
    };
    void (__cdecl *release)(void *) = GetProcAddress(crt, "free");
    size_t (__cdecl *format)(char *, size_t, const char *, const int *, void *) =
        GetProcAddress(crt, "_Strftime");
    void *data[6];
    if (!release || !format) return 0;
    for (unsigned i = 0; i < 6; ++i) {
        void *(__cdecl *get)(void) = GetProcAddress(crt, names[i]);
        if (!get || !(data[i] = get())) return 0;
        for (unsigned j = 0; j < i; ++j)
            if (data[i] == data[j]) return 0;
        if (i < 4) {
            unsigned k = 0;
            do {
                unsigned ch = (i & 1) ? ((uint16_t *)data[i])[k] : ((unsigned char *)data[i])[k];
                if (ch != (unsigned)expect[i / 2][k]) return 0;
            } while (expect[i / 2][k++]);
        } else {
            static const int tm[] = {56, 4, 17, 29, 1, 124, 4, 59, 0};
            char out[8];
            if (format(out, sizeof out, "%a %b", tm, data[i]) != 7 ||
                out[0] != 'T' || out[4] != 'F' || out[7]) return 0;
        }
    }
    for (unsigned i = 0; i < 6; ++i) release(data[i]);
    return 1;
}
#endif

static int test_crt_date(void) {
    uintptr_t crt = GetModuleHandleA("ucrtbase.dll");
    size_t (__cdecl *format)(char *, size_t, const char *, const int *, void *) =
        GetProcAddress(crt, "_Strftime");
    static const int tm[] = {56, 4, 17, 29, 1, 124, 4, 59, 0};
#ifdef _WIN64
    int64_t (*make_time)(int *) = GetProcAddress(crt, "_mktime64");
    static int leap[] = {0, 60, 23, 28, 1, 124, 0, 0, -1};
    if (!make_time || make_time(leap) != 1709164800 || leap[3] != 29 || leap[6] != 4 ||
        leap[7] != 59 || leap[8] != 0)
        return 0;
    if (!test_time_names(crt)) return 0;
#endif
    char out[64];
    static const char expected[] = "Thu Feb 2024-02-29 17:04:56 PM 060 4 %";
    if (!format || format(out, sizeof out, "%a %b %F %T %p %j %#M %%", tm, NULL) != sizeof expected - 1)
        return 0;
    for (size_t i = 0; i < sizeof expected; ++i)
        if (out[i] != expected[i])
            return 0;
    out[4] = '!';
    if (format(out, 4, "%Y", tm, NULL) || out[0] || out[4] != '!' ||
        format(out, 5, "%Y", tm, NULL) != 4 || out[4])
        return 0;
    static const int invalid_month[] = {0, 0, 0, 0, 12, 0, 0, 0, 0};
    return !format(out, sizeof out, "%B", invalid_month, NULL) && !out[0] && *_errno() == 22;
}

static int test_wdupenv(void) {
    uintptr_t crt = GetModuleHandleA("ucrtbase.dll");
    int (__cdecl *duplicate)(uint16_t **, size_t *, const uint16_t *) = GetProcAddress(crt, "_wdupenv_s");
    void (__cdecl *release)(void *) = GetProcAddress(crt, "free");
    uint16_t *value = (void *)1;
    size_t count = SIZE_MAX;
    if (!duplicate || !release || duplicate(&value, &count, NULL) != 22 || *_errno() != 22 ||
        value || count || duplicate(NULL, NULL, L"WXE_Dup") != 22 ||
        !SetEnvironmentVariableW(L"WXE_Dup", L"AΩ") ||
        duplicate(&value, &count, L"wxe_dup") || !value || count != 3 ||
        !SetEnvironmentVariableW(L"WXE_Dup", L"") || value[0] != 'A' || value[1] != 0x3a9 || value[2])
        return 0;
    release(value);
    if (duplicate(&value, NULL, L"WXE_Dup") || !value || *value)
        return 0;
    release(value);
    return SetEnvironmentVariableW(L"WXE_Dup", NULL) &&
           !duplicate(&value, &count, L"WXE_Dup") && !value && !count;
}
#ifdef _M_X64
__declspec(dllimport) int _controlfp_s(unsigned *, unsigned, unsigned);
__declspec(dllimport) int __fpe_flt_rounds(void);
static int test_sse_control(void) {
    unsigned before, current, mx, restored;
    unsigned short x87, check;
    __asm__ volatile("fnstcw %0" : "=m"(x87));
    if (_controlfp_s(&before, 0, 0) || _controlfp_s(&current, 0x100, 0x300) ||
        (current & 0x300) != 0x100 || _controlfp_s(0, 0x8001f, 0x8001f))
        return 0;
    __asm__ volatile("stmxcsr %0" : "=m"(mx));
    __asm__ volatile("fnstcw %0" : "=m"(check));
    return x87 == check && (mx & 0x7f80) == 0x3f80 && __fpe_flt_rounds() == 3 &&
           !_controlfp_s(0, 0x200, 0x300) && __fpe_flt_rounds() == 2 &&
           !_controlfp_s(0, 0x300, 0x300) && __fpe_flt_rounds() == 0 &&
           !_controlfp_s(0, 0, 0x300) && __fpe_flt_rounds() == 1 &&
           _controlfp_s(0, 0, 0x30000) == 22 &&
           !_controlfp_s(&restored, before, 0x31f) && before == restored;
}
#endif

static int test_crt_util(void) {
#ifdef _M_X64
    if (!test_sse_control()) return 0;
#endif
    if (!test_wdupenv()) return 0;
    unsigned char v[][3] = {{8,1,18},{2,2,12},{2,3,12},{1,4,11},{4,5,14},{9,6,19},{0,7,10}};
    qsort(v, sizeof(v)/3, 3, compare_key);
    for (unsigned i = 0; i < sizeof(v)/3; ++i)
        if ((i && v[i-1][0] > v[i][0]) || v[i][2] != 10 + v[i][0])
            return 0;
    *_errno() = 0;
    qsort(v, (size_t)-1, 3, compare_key);
    if (*_errno() != 22)
        return 0;
    char out[5] = {0,0,0,0,'!'};
    if (strerror_s(out, 4, 22) || out[0] != 'I' || out[2] != 'v' || out[3] || out[4] != '!' ||
        strerror_s(out, 0, 0) != 22 || strerror(2)[0] != 'N' || strerror(-1)[0] != 'U')
        return 0;
    int64_t t;
    if (!test_crt_date() || _time64(&t) <= 0 || _time64(0) < t)
        return 0;
    _clearfp();
    unsigned mx;
    __asm__ volatile("stmxcsr %0" : "=m"(mx));
    mx |= 4;
    __asm__ volatile("ldmxcsr %0" : : "m"(mx));
    return (_statusfp() & 8) && (_clearfp() & 8) && !_statusfp();
}
