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
API uint32_t inet_addr(const char *);
API void freeaddrinfo(struct AnsiInfo *);
static void test_ansi_lookup(void) {
#else
static void test_ansi_lookup(uintptr_t dll) {
    int (*getaddrinfo)(const char *, const char *, const struct AnsiInfo *, struct AnsiInfo **) =
        GetProcAddress(dll, "getaddrinfo");
    void (*freeaddrinfo)(struct AnsiInfo *) = GetProcAddress(dll, "freeaddrinfo");
    uint32_t (*inet_addr)(const char *) = GetProcAddress(dll, "inet_addr");
    if (!getaddrinfo || !freeaddrinfo || !inet_addr ||
        inet_addr != GetProcAddress(dll, (const char *)11)) ExitProcess(61);
#endif
    if (inet_addr("4.003.002.0x10") != 0x10020304 || inet_addr("127.1") != 0x0100007f ||
        inet_addr("127.0.0x0102") != 0x0201007f || inet_addr("0x7f000001") != 0x0100007f ||
        inet_addr(" ") != 0 || inet_addr("") != UINT32_MAX || inet_addr("0x") != UINT32_MAX ||
        inet_addr("256.0.0.1") != UINT32_MAX || inet_addr("1.2.65536") != UINT32_MAX ||
        inet_addr("1.2.3.4.5") != UINT32_MAX || inet_addr("4294967296") != UINT32_MAX ||
        inet_addr("08") != UINT32_MAX || inet_addr("127.") != UINT32_MAX) ExitProcess(66);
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
    // A non-null empty name requests the local adapter, whereas a null
    // passive name asks Winsock for an unspecified bind address.
    hints.flags = 1;
    hints.type = 2;
    if (getaddrinfo("", "49707", &hints, &list) || !list || list->family != 2 ||
        list->protocol != 17 || list->addr[2] != 0xc2 || list->addr[3] != 0x2b ||
        !(list->addr[4] | list->addr[5] | list->addr[6] | list->addr[7]))
        ExitProcess(2861);
    freeaddrinfo(list);
    if (getaddrinfo(0, "49707", &hints, &list) || !list ||
        (list->addr[4] | list->addr[5] | list->addr[6] | list->addr[7]))
        ExitProcess(2862);
    freeaddrinfo(list);
    if (getaddrinfo(".", "49707", &hints, &list) != 11001 || list)
        ExitProcess(2863);
    hints.type = 1;
    hints.flags = 4;
    if (getaddrinfo("localhost", 0, &hints, &list) != 11001 || list ||
        getaddrinfo("127.0.0.1", "65536", &hints, &list) != 10109 || list)
        ExitProcess(65);
}
