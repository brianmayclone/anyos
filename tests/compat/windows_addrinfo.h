// SPDX-License-Identifier: MIT
struct AnsiInfo {
    int flags, family, type, protocol;
    uintptr_t len;
    char *canon;
    uint8_t *addr;
    struct AnsiInfo *next;
};

#ifdef _M_IX86
API int getaddrinfo(const char *, const char *, const struct AnsiInfo *, struct AnsiInfo **);
API void freeaddrinfo(struct AnsiInfo *);
static void test_ansi_lookup(void) {
#else
static void test_ansi_lookup(uintptr_t dll) {
    int (*getaddrinfo)(const char *, const char *, const struct AnsiInfo *, struct AnsiInfo **) =
        GetProcAddress(dll, "getaddrinfo");
    void (*freeaddrinfo)(struct AnsiInfo *) = GetProcAddress(dll, "freeaddrinfo");
    if (!getaddrinfo || !freeaddrinfo) ExitProcess(61);
#endif
    static struct AnsiInfo hints = {.flags = 2, .type = 1};
    struct AnsiInfo *list = 0;
    if (getaddrinfo("localhost", "https", &hints, &list) || !list || !list->next ||
        list->family != 2 || list->len != 16 || list->protocol != 6 || !list->canon ||
        list->addr[2] != 1 || list->addr[3] != 187 || list->addr[4] != 127 ||
        list->next->family != 23 || list->next->canon)
        ExitProcess(62);
    for (unsigned i = 0; i < sizeof("localhost"); ++i)
        if (list->canon[i] != "localhost"[i]) ExitProcess(63);
    freeaddrinfo(list);
    hints.family = 2;
    if (getaddrinfo("localhost.", 0, &hints, &list) || !list || list->addr[4] != 127)
        ExitProcess(64);
    freeaddrinfo(list);
    hints.flags = 4;
    if (getaddrinfo("localhost", 0, &hints, &list) != 11001 || list ||
        getaddrinfo("127.0.0.1", "65536", &hints, &list) != 10109 || list)
        ExitProcess(65);
}
