/* SPDX-License-Identifier: MIT */
/* Host fixture for the guest probe's response checks. No sockets are opened. */
#include <assert.h>
#include <stdint.h>
#include <string.h>

#define SERVER_PORT 8080
enum { SYS_TCP_CONNECT, SYS_TCP_SEND, SYS_TCP_RECV, SYS_TCP_CLOSE };

static uint8_t response[4 * 1024 * 1024 + 256];
static size_t length, offset, chunk;
static unsigned connects, closes;
static int fail_first;

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c) {
    if (nr == SYS_TCP_CONNECT) {
        connects++;
        offset = 0;
        if (connects == 1 && fail_first == 1)
            return UINT32_MAX;
        return 42;
    }
    assert(a == 42);
    switch (nr) {
    case SYS_TCP_SEND:
        assert(c >= 7 && memcmp((const void *)(uintptr_t)b,
                                length > 256 ? "GET /b " : "GET /s ", 7) == 0);
        return connects == 1 && fail_first == 2 ? 0 : (uint32_t)c;
    case SYS_TCP_RECV: {
        size_t available = connects == 1 && fail_first == 6 ? length - 1 : length;
        size_t n = available - offset;
        if (n > chunk)
            n = chunk;
        assert(n <= c);
        memcpy((void *)(uintptr_t)b, response + offset, n);
        offset += n;
        return (uint32_t)n;
    }
    case SYS_TCP_CLOSE:
        closes++;
        return 0;
    default:
        assert(0);
        return UINT32_MAX;
    }
}

#include "probe_fetch.h"

static void check(const char *header, size_t body, size_t fragment, int corrupt, int expected) {
    offset = connects = closes = 0;
    chunk = fragment;
    length = strlen(header);
    assert(length + body <= sizeof response);
    memcpy(response, header, length);
    for (size_t i = 0; i < body; i++)
        response[length++] = (uint8_t)(i * 37 ^ (i >> 8) ^ (i >> 16));
    if (corrupt)
        response[length - 1] ^= 1;
    int result = body > 256 ? fetch('b', 4 * 1024 * 1024) : fetch('s', 64);
    assert(result == expected);
    assert(connects == 1 && closes == 1);
}

int main(void) {
    const char *ok = "HTTP/1.1 200 OK\r\nContent-Length: 64\r\n\r\n";
    check("HTTP/1.0 200 OK\r\n\r\n", 4 * 1024 * 1024, 16384, 0, 0);
    check("HTTP/1.0 200 OK\r\n\r\n", 4 * 1024 * 1024, 16383, 1, 4);
    check(ok, 64, 256, 0, 0);
    check(ok, 64, 1, 0, 0); /* Split status, header terminator and body. */
    check("HTTP/1.0 200 OK\r\n\r\n", 64, 7, 0, 0);
    check(ok, 64, 5, 1, 4);
    check(ok, 65, 256, 0, 4);
    check("HTTP/1.1 503 Busy\r\n\r\n", 64, 1, 0, 4);
    check("HTTP/1.1 2000 OK\r\n\r\n", 64, 3, 0, 4);
    check("HTTP/1.1 200\tOK\r\n\r\n", 64, 4, 0, 4);
    check("HTTP/1.2 200 OK\r\n\r\n", 64, 9, 0, 4);
    check("", 0, 1, 0, 3);
    check("HTTP/1.1 200 OK\r\n\r", 0, 1, 0, 3);
    check(ok, 0, 8, 0, 5);
    check(ok, 63, 11, 0, 6);
    check(ok, 65, 1, 0, 4);
    check(ok, 64, 4, 0, 0);
    for (fail_first = 0; fail_first <= 2; ++fail_first) {
        int first = -1;
        connects = closes = offset = 0;
        assert(after_exit(&first) == 0);
        assert(first == fail_first);
        assert(connects == (fail_first ? 2u : 1u));
        assert(closes == (fail_first == 2 ? 2u : 1u));
    }
    fail_first = 6;
    connects = closes = 0;
    int first;
    assert(after_exit(&first) == 0 && first == 6);
    assert(connects == 2 && closes == 2);
    connects = closes = fail_first = 0;
    length--;
    assert(after_exit(&first) == 6 && first == 6);
    assert(connects == 2 && closes == 2);
    return 0;
}
