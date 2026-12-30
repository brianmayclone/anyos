#pragma once

/* 0 when all bytes arrived as they were sent */
static int fetch(char file, uint32_t bytes) {
    struct {
        unsigned char host[4];
        uint16_t port, pad;
        uint32_t timeout;
    } dest = {{10, 0, 2, 2}, SERVER_PORT, 0, 3000};
    uint32_t sock = call(SYS_TCP_CONNECT, (uintptr_t)&dest, 0, 0);
    if (sock == UINT32_MAX)
        return 1;
    char req[] = "GET /0 HTTP/1.1\r\nHost: 10.0.2.2\r\nConnection: close\r\n\r\n";
    req[5] = file;
    int status = call(SYS_TCP_SEND, sock, (uintptr_t)req, sizeof(req) - 1) == sizeof(req) - 1 ? 0 : 2;
    uint32_t pos = 0, header = 0, seen = 0;
    const char prefix[] = "HTTP/1.0 200 ";
    int data = 0;
    while (!status) {
        static uint8_t buf[16384];
        uint32_t n = call(SYS_TCP_RECV, sock, (uintptr_t)buf, sizeof buf);
        /* Connection: close. Even a separate last fragment must count. */
        if (!n && data && pos == bytes)
            break;
        if (!n || n > sizeof buf) {
            status = !data || pos == bytes ? 3 : pos == 0 ? 5 : 6;
            break;
        }
        for (uint32_t i = 0; i < n; i++) {
            if (!data) {
                if (seen < sizeof(prefix) - 1) {
                    if (buf[i] != prefix[seen] && !(seen == 7 && buf[i] == '1')) {
                        status = 4;
                        break;
                    }
                    seen++;
                }
                header = (header << 8) | buf[i];
                data = header == 0x0d0a0d0a;
            } else if (pos >= bytes || buf[i] != (uint8_t)(pos * 37 ^ (pos >> 8) ^ (pos >> 16))) {
                status = 4;
                break;
            } else {
                pos++;
            }
        }
    }
    call(SYS_TCP_CLOSE, sock, 0, 0);
    return status;
}

/* Only the parent in the termination probe may retry. */
static inline int after_exit(int *first) {
    *first = fetch('s', 64);
    return *first ? fetch('s', 64) : 0;
}
