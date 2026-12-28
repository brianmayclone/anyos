// SPDX-License-Identifier: MIT
// Helpers that keep the connection to their server after a complete answer.
// The next request of this process to the same server takes one over, which
// saves the start of a helper and the handshakes. See src/http.rs.
enum { POOL = 4, KEEP = 10000 }; // a helper itself waits 15 seconds
static struct {
    Handle tx, rx;
    u32 since, principal;
    int secure;
    unsigned short port;
    char host[254];
} pool[POOL];

static int same_host(const char *a, const char *b) {
    while (*a && *a == *b)
        ++a, ++b;
    return *a == *b;
}
static int fresh(u32 i) { return pool[i].tx && GetTickCount() - pool[i].since < KEEP; }

// What a server may do is decided for each account, so a service that acts
// for its callers never hands a connection from one to another. There are no
// proxies, client certificates or weaker checks here that could differ. One
// with an NTLM or Negotiate sign-in is never kept, see src/http.rs.
static int pool_key(const Http *p, u32 *principal) {
    return WxeCurrentPrincipal(principal) && length(p->host) < sizeof pool[0].host;
}

static int pool_take(const Http *p, u32 port, int secure, Handle *tx, Handle *rx) {
    Handle old[2 * POOL];
    u32 principal, count = 0;
    int found = 0;
    if (!pool_key(p, &principal))
        return 0;
    enter();
    for (u32 i = 0; i < POOL; ++i) {
        if (!pool[i].tx)
            continue;
        if (!fresh(i)) {
            old[count++] = pool[i].tx, old[count++] = pool[i].rx;
            pool[i].tx = 0;
        } else if (!found && pool[i].port == port && pool[i].secure == secure && pool[i].principal == principal &&
                   same_host(pool[i].host, p->host)) {
            *tx = pool[i].tx, *rx = pool[i].rx;
            pool[i].tx = 0;
            found = 1;
        }
    }
    leave();
    while (count)
        CloseHandle(old[--count]);
    return found;
}

// Takes over both pipes of a request whose answer has been read to its end.
static void pool_give(Http *p) {
    u32 principal, slot = 0, port = p->port;
    int secure = (p->flags & 0x800000) != 0;
    Handle tx = p->spare, rx = p->rx;
    p->spare = p->rx = 0;
    if (tx && pool_key(p, &principal)) {
        enter();
        for (u32 i = 0; i < POOL; ++i) {
            if (!pool[i].tx) {
                slot = i;
                break;
            }
            if ((int)(pool[i].since - pool[slot].since) < 0)
                slot = i;
        }
        Handle old_tx = pool[slot].tx, old_rx = old_tx ? pool[slot].rx : 0;
        pool[slot].tx = tx, pool[slot].rx = rx;
        pool[slot].since = GetTickCount(), pool[slot].principal = principal;
        pool[slot].secure = secure, pool[slot].port = (unsigned short)(port ? port : secure ? 443 : 80);
        __builtin_memcpy(pool[slot].host, p->host, length(p->host) + 1);
        leave();
        tx = old_tx, rx = old_rx;
    }
    if (tx)
        CloseHandle(tx);
    if (rx)
        CloseHandle(rx);
}
