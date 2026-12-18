// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint64_t Id;
#define API __declspec(dllimport) U
API HttpInitialize(U, U, void *);
API HttpTerminate(U, void *);
API HttpCreateServerSession(U, Id *, U);
API HttpCreateUrlGroup(Id, Id *, U);
API HttpCreateRequestQueue(U, const uint16_t *, void *, U, Id *);
API HttpAddUrlToUrlGroup(Id, const uint16_t *, Id, U);
API HttpCloseServerSession(Id);
API HttpCloseUrlGroup(Id);
API HttpCloseRequestQueue(Id);
API HttpShutdownRequestQueue(Id);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    Id server = 0, group = 0, queue = 0;
    if (HttpCreateServerSession(2, &server, 0) != 1114 || server ||
        HttpInitialize(2, 0, 0) != 87 || HttpInitialize(2, 1, 0) || HttpInitialize(2, 1, 0))
        ExitProcess(1);
    if (HttpCreateServerSession(1, &server, 0) != 1306 || HttpCreateServerSession(2, &server, 0) ||
        HttpCreateUrlGroup(server, &group, 0) || !group || !server || group == server)
        ExitProcess(2);
    if (HttpCreateRequestQueue(2, L"named", 0, 0, &queue) != 50 || queue ||
        HttpCreateRequestQueue(2, 0, 0, 0, &queue) || HttpShutdownRequestQueue(group) != 6 ||
        HttpAddUrlToUrlGroup(group, L"http://localhost:9000/", 0, 0) != 50)
        ExitProcess(3);
    if (HttpTerminate(1, 0) || HttpCloseServerSession(server) || !HttpCloseUrlGroup(group) ||
        HttpShutdownRequestQueue(queue) || HttpCloseRequestQueue(queue) ||
        HttpCloseRequestQueue(queue) != 6 || HttpTerminate(1, 0) || !HttpTerminate(1, 0))
        ExitProcess(4);
    ExitProcess(0);
}
