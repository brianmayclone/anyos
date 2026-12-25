// SPDX-License-Identifier: MIT
// GetExtendedTcpTable names the process behind both ends of a connection.
typedef unsigned U;
typedef unsigned short W;
#ifdef _WIN64
typedef unsigned long long H;
#else
typedef unsigned H;
#endif
#define I __declspec(dllimport)
#define A __stdcall
I __declspec(noreturn) void A ExitProcess(U);
I U A GetCurrentProcessId(void);
I U A GetExtendedTcpTable(void *, U *, int, U, U, U);
I U A GetTcpTable(void *, U *, int);
I int A WSAStartup(U, void *);
I H A socket(int, int, int);
I int A bind(H, const void *, int);
I int A listen(H, int);
I int A getsockname(H, void *, int *);
I int A connect(H, const void *, int);
I H A accept(H, void *, int *);
I int A closesocket(H);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
typedef struct { U state, local, local_port, remote, remote_port, process; } Row;
static struct { U count; Row row[256]; } table;
static unsigned char data[1024];

static const Row *find(U local, U remote) {
    for (U i = 0; i < table.count; ++i)
        if (table.row[i].local_port == local && (!remote || table.row[i].remote_port == remote)) return table.row + i;
    return 0;
}
static void load(U kind) {
    U size = sizeof table;
    CHECK(5, !GetExtendedTcpTable(&table, &size, 1, 2, kind, 0) && size == 4 + table.count * sizeof(Row));
}

void start(void) {
    CHECK(1, !WSAStartup(0x202, data));
    struct { W family, port; U address; U zero[2]; } name = {2, 0, 0x0100007f, {0, 0}}, client = name;
    int length = sizeof name;
    H server = socket(2, 1, 6), one = socket(2, 1, 6);
    CHECK(2, !bind(server, &name, sizeof name) && !listen(server, 4) && !getsockname(server, &name, &length));
    CHECK(3, !connect(one, &name, sizeof name) && !getsockname(one, &client, &length));
    H two = accept(server, 0, 0);
    CHECK(4, two != (H)-1);
    U me = GetCurrentProcessId();

    load(5); // all, with processes
    const Row *row = find(client.port, name.port);
    CHECK(6, row && row->state == 5 && row->process == me && row->local == 0x0100007f && row->remote == 0x0100007f);
    row = find(name.port, client.port);
    CHECK(7, row && row->state == 5 && row->process == me);
    for (U i = 1; i < table.count; ++i)
        CHECK(8, __builtin_bswap32(table.row[i - 1].local) <= __builtin_bswap32(table.row[i].local));
    load(3); // only listeners
    row = find(name.port, 0);
    CHECK(9, row && row->state == 2 && row->process == me && !find(client.port, 0));
    load(4); // only connections
    for (U i = 0; i < table.count; ++i) CHECK(10, table.row[i].state != 2);
    CHECK(11, find(client.port, name.port));

    U size = 0;
    CHECK(12, GetTcpTable(0, &size, 0) == 122 && size >= 4 + 3 * 20);
    CHECK(13, GetExtendedTcpTable(0, 0, 0, 2, 5, 0) == 87 && GetExtendedTcpTable(0, &size, 0, 3, 5, 0) == 87);
    size = 0;
    CHECK(14, GetExtendedTcpTable(0, &size, 0, 23, 5, 0) == 122 && size >= 4);
    closesocket(one);
    closesocket(two);
    closesocket(server);
    ExitProcess(0);
}
