// SPDX-License-Identifier: MIT
// WinINet on the HTTP objects and native worker of http.c. Only direct or
// current-profile connections exist. Keep WinINet's option IDs, context
// values, handle types and character counts at the ABI boundary.
typedef struct {
    u32 option;
    union {
        u32 flags;
        u16 *text;
        u32 file_time[2];
    } value;
} ConnectionOption;
typedef struct {
    u32 size;
    const u16 *name;
    u32 count, error;
    ConnectionOption *options;
} ConnectionList;
_Static_assert(sizeof(ConnectionOption) == (sizeof(void *) == 4 ? 12 : 16), "INTERNET_PER_CONN_OPTION");
_Static_assert(sizeof(ConnectionList) == (sizeof(void *) == 4 ? 20 : 32), "INTERNET_PER_CONN_OPTION_LIST");

static int connection_options(ConnectionList *list, u32 *size) {
    if (!list || *size < sizeof *list) {
        *size = sizeof *list;
        return fail(122);
    }
    if (list->size != sizeof *list || !list->count || list->count > 32 || !list->options)
        return fail(87);
    if (list->name)
        return fail(50);
    u32 seen = 0;
    for (u32 i = 0; i < list->count; i++) {
        u32 id = list->options[i].option;
        if (((id < 1 || id > 4) && id != 10) || (seen & (1u << id))) {
            list->error = i;
            return fail(87);
        }
        seen |= 1u << id;
    }
    Config cfg = {0};
    if (!WinHttpGetIEProxyConfigForCurrentUser(&cfg) && GetLastError() != 2)
        return 0;
    u32 flags = (cfg.proxy ? 2 : 0) | (cfg.url ? 4 : 0) | (cfg.detect ? 8 : 0);
    for (u32 i = 0; i < list->count; i++) {
        ConnectionOption *item = list->options + i;
        if (item->option == 1 || item->option == 10) {
            item->value.flags = flags ? flags : 1;
        } else {
            // The caller owns these strings and releases them with GlobalFree.
            u16 **value = item->option == 2 ? &cfg.proxy : item->option == 3 ? &cfg.bypass : &cfg.url;
            item->value.text = *value;
            *value = NULL;
        }
    }
    GlobalFree(cfg.url);
    GlobalFree(cfg.proxy);
    GlobalFree(cfg.bypass);
    *size = sizeof *list;
    return 1;
}

static u32 inet_timeouts[4] = {UINT32_MAX, 60000, 30000, 30000};
static u32 *inet_timeout(u32 *t, u32 id) {
    return id == 2 ? t + 1 : id == 5 || id == 7 ? t + 2 : id == 6 || id == 8 ? t + 3 : NULL;
}
static int query_option(Handle h, u32 id, void *data, u32 *size, int ansi) {
    if (!size)
        return fail(87);
    if (!h && id == 75)
        return ansi ? fail(50) : connection_options(data, size);
    u32 value;
    if (id == 40) { // INTERNET_VERSION_INFO
        static const u32 version[2] = {1, 2};
        u32 e = copy_out(version, sizeof version, data, size);
        return e ? fail(e) : 1;
    }
    if (id == 50 || (!h && inet_timeout(inet_timeouts, id))) {
        value = id == 50 ? 1 : *inet_timeout(inet_timeouts, id); // INTERNET_STATE_CONNECTED
        u32 e = copy_out(&value, 4, data, size);
        return e ? fail(e) : 1;
    }
    if (id == 41 || id == 34) {
        Http *p = get(h, id == 34 ? REQUEST : 0);
        if (!p)
            return 0;
        char *url = id == 34 ? request_url(p) : NULL;
        const char *text = id == 34 ? url : p->agent;
        u32 n = (u32)length(text);
        u32 e = ansi ? copy_out(text ? text : "", n + 1, data, size) : wide_out(text, n, data, size);
        if (!e && ansi)
            *size = n;
        free(url);
        return finish(p, e);
    }
    Http *p = get(h, 0);
    if (!p)
        return 0;
    u32 *t = inet_timeout(p->timeouts, id);
    if (t)
        value = *t;
    else if (id == 9)
        value = p->kind == SESSION ? 1 : p->kind == CONNECTION ? 4 : 13;
    else if (id == 3)
        value = p->retries;
    else if (id == 65 && p->internet)
        value = p->decoding;
    else if (id == 23) // INTERNET_REQFLAG_NO_HEADERS
        value = p->received ? 0 : 8;
    else if (id == 24)
        value = 0; // No extended error text.
    else if (id == 31)
        value = p->security | ((p->flags & 0x800000) ? 1 : 0);
    else if (id == 21 || id == 45)
        return finish(p, copy_out(id == 21 ? &p->parent : &p->context, sizeof(Handle), data, size));
    else
        return finish(p, 12009);
    return finish(p, copy_out(&value, 4, data, size));
}
int WIN(InternetQueryOptionW, 16) InternetQueryOptionW(Handle h, u32 id, void *data, u32 *size) {
    return query_option(h, id, data, size, 0);
}
int WIN(InternetQueryOptionA, 16) InternetQueryOptionA(Handle h, u32 id, void *data, u32 *size) {
    return query_option(h, id, data, size, 1);
}
static int text_option(Handle h, u32 id, const char *text) {
    Http *p = get(h, 0);
    char *copy = duplicate(text);
    if (!p || !copy) {
        free(copy);
        return p ? finish(p, 8) : 0;
    }
    char **field = id == 28 ? &p->user : id == 29 ? &p->password : &p->agent;
    free(*field);
    *field = copy;
    return finish(p, 0);
}
int WIN(InternetSetOptionW, 16) InternetSetOptionW(Handle h, u32 id, const void *data, u32 n) {
    if (id == 42) { // END_BROWSER_SESSION
        forget_cookies(0, 0);
        return 1;
    }
    if (id == 37 || id == 39)
        return 1; // Settings are read again for every request.
    if (id == 28 || id == 29 || id == 41) {
        char *text = ascii(data, n ? n : UINT32_MAX, 4096, 0);
        int ok = text ? text_option(h, id, text) : fail(87);
        free(text);
        return ok;
    }
    if (id == 84) { // CLIENT_CERT_CONTEXT: none is ever sent.
        Http *p = get(h, REQUEST);
        return p ? finish(p, data ? 50 : 0) : 0;
    }
    if (id == 45 && data && n == sizeof(uintptr_t)) {
        Http *p = get(h, 0);
        if (!p)
            return 0;
        __builtin_memcpy(&p->context, data, n);
        return finish(p, 0);
    }
    u32 value;
    if (!data || n != 4)
        return fail(id == 45 || id < 90 ? 87 : 12009);
    __builtin_memcpy(&value, data, 4);
    // SUPPRESS_BEHAVIOR: no cookie or policy is kept beyond the process.
    // IGNORE_OFFLINE and the connection limits need no action.
    if (id == 81 || id == 77 || id == 73 || id == 74)
        return 1;
    if (!h) {
        u32 *t = inet_timeout(inet_timeouts, id);
        if (!t)
            return fail(12009);
        *t = value ? value : UINT32_MAX;
        return 1;
    }
    Http *p = get(h, 0);
    if (!p)
        return 0;
    u32 *t = inet_timeout(p->timeouts, id), e = 0;
    if (t)
        *t = value ? value : UINT32_MAX;
    else if (id == 3)
        p->retries = value;
    else if (id == 31)
        p->security = value & ~1u; // Validation always stays complete.
    else if (id == 65 && p->internet) // INTERNET_OPTION_HTTP_DECODING
        p->decoding = !!value;
    else if (id != 62) // ERROR_MASK
        e = 12009;
    return finish(p, e);
}
int WIN(InternetSetOptionA, 16) InternetSetOptionA(Handle h, u32 id, const void *data, u32 n) {
    if (id != 28 && id != 29 && id != 41)
        return InternetSetOptionW(h, id, data, n);
    u32 count = n ? n : UINT32_MAX;
    u16 *text = widen_ascii(data, &count, 4097);
    int ok = text ? InternetSetOptionW(h, id, text, count) : fail(87);
    u32 e = GetLastError();
    free(text);
    return ok ? 1 : fail(e);
}
static Handle open_internet(const u16 *agent, u32 access, const void *proxy, const void *bypass, u32 flags,
                            int ansi) {
    // PRECONFIG_WITH_NO_AUTOPROXY differs only in scripts, which never run.
    if ((access != 0 && access != 1 && access != 4) || (flags & ~(u32)ASYNC))
        return fail(50);
    if (access == 1 && (proxy || bypass))
        return fail(87);
    Handle h = open_session(agent, access == 1, flags, 1, ansi);
    Http *p = h ? get(h, SESSION) : NULL;
    if (!p)
        return 0;
    __builtin_memcpy(p->timeouts, inet_timeouts, sizeof p->timeouts);
    finish(p, 0);
    return h;
}
Handle WIN(InternetOpenW, 20)
    InternetOpenW(const u16 *agent, u32 access, const u16 *proxy, const u16 *bypass, u32 flags) {
    return open_internet(agent, access, proxy, bypass, flags, 0);
}
Handle WIN(InternetOpenA, 20)
    InternetOpenA(const char *agent, u32 access, const char *proxy, const char *bypass, u32 flags) {
    u32 n = UINT32_MAX;
    u16 *wide = agent ? widen_ascii(agent, &n, 4097) : NULL;
    if (agent && !wide)
        return fail(87);
    Handle h = open_internet(wide, access, proxy, bypass, flags, 1);
    u32 e = GetLastError();
    free(wide);
    return h ? h : fail(e);
}
int WIN(InternetCloseHandle, 4) InternetCloseHandle(Handle h) { return WinHttpCloseHandle(h); }
WIN(InternetSetStatusCallbackW, 8)
Notify InternetSetStatusCallbackW(Handle h, Notify proc) {
    if (proc == (Notify)UINTPTR_MAX) {
        fail(87);
        return (Notify)UINTPTR_MAX;
    }
    Http *p = get(h, 0);
    if (!p)
        return (Notify)UINTPTR_MAX;
    Notify old = p->internet_notify;
    p->internet_notify = proc;
    p->ansi = 0;
    finish(p, 0);
    return old;
}
WIN(InternetSetStatusCallbackA, 8)
Notify InternetSetStatusCallbackA(Handle h, Notify proc) {
    Notify old = InternetSetStatusCallbackW(h, proc);
    Http *p = old == (Notify)UINTPTR_MAX ? NULL : get(h, 0);
    if (p) {
        p->ansi = 1; // Redirect notices carry text.
        finish(p, 0);
    }
    return old;
}
static Handle set_context(Handle h, uintptr_t context) {
    Http *p = get(h, 0);
    if (!p)
        return 0;
    p->context = context;
    p->calls++;
    drop(p, &p->busy); // The callback may use or close the new handle.
    int alive = progress(p, INET_CREATED, &h, sizeof h);
    drop(p, &p->calls);
    return alive ? h : fail(12017);
}
Handle WIN(InternetConnectW, 32)
    InternetConnectW(Handle h, const u16 *host, u16 port, const u16 *user, const u16 *password, u32 service,
                     u32 flags, uintptr_t context) {
    // HTTP only. EXISTING_CONNECT and PASSIVE concern FTP.
    if (service != 3 || (flags & ~0x28000000u))
        return fail(50);
    char *name = user ? ascii(user, UINT32_MAX, 256, 0) : NULL;
    char *secret = password ? ascii(password, UINT32_MAX, 4096, 0) : duplicate("");
    Handle connection = 0;
    u32 err = 87;
    if ((!user || name) && secret && !(connection = WinHttpConnect(h, host, port, 0)))
        err = GetLastError();
    Http *p = connection && name && *name ? get(connection, 0) : NULL;
    if (p) {
        free(p->user);
        free(p->password);
        p->user = name;
        p->password = secret;
        name = secret = NULL;
        finish(p, 0);
    }
    free(name);
    free(secret);
    return connection ? set_context(connection, context) : fail(err);
}
Handle WIN(InternetConnectA, 32)
    InternetConnectA(Handle h, const char *host, u16 port, const char *user, const char *password,
                     u32 service, u32 flags, uintptr_t context) {
    const char *in[3] = {host, user, password};
    u16 *out[3];
    int bad = 0;
    for (u32 i = 0; i < 3; i++) {
        u32 n = UINT32_MAX;
        out[i] = in[i] ? widen_ascii(in[i], &n, 4097) : NULL;
        bad |= in[i] && !out[i];
    }
    Handle r = bad ? fail(87) : InternetConnectW(h, out[0], port, out[1], out[2], service, flags, context);
    u32 e = GetLastError();
    for (u32 i = 0; i < 3; i++)
        free(out[i]);
    return r ? r : fail(e);
}
// Cache, prefetch and dialog hints need no action: there is no cache and no
// dialog. Never accept a flag that disables certificate checks or that asks
// for a cached copy only.
static int refused(u32 flags) { return (flags & (0x01000000u | 0x3000u | 0xfu)) != 0; }
static Handle set_request(Handle h, u32 flags, uintptr_t context) {
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    p->inet_flags = flags;
    if (flags & 0x200000) // NO_AUTO_REDIRECT
        p->disabled |= 2;
    if (flags & 0x80000) // NO_COOKIES
        p->disabled |= 1;
    finish(p, 0);
    return set_context(h, context);
}
// A path may come decoded from InternetCrackUrl. A space would end the target
// in the request line, so it is sent as %20. No copy without a space.
static int path_target(const u16 *path, u16 **out) {
    u32 n = 0, spaces = 0;
    *out = NULL;
    for (; path && n < 16385 && path[n]; n++)
        spaces += path[n] == ' ';
    if (!spaces)
        return 0;
    u16 *s = *out = malloc((n + 2 * spaces + 1) * 2);
    if (!s)
        return 8;
    for (u32 i = 0; i < n; i++) {
        if (path[i] != ' ') {
            *s++ = path[i];
            continue;
        }
        *s++ = '%';
        *s++ = '2';
        *s++ = '0';
    }
    *s = 0;
    return 0;
}
Handle WIN(HttpOpenRequestW, 32)
    HttpOpenRequestW(Handle h, const u16 *verb, const u16 *path, const u16 *version, const u16 *referer,
                     const u16 *const *accept, u32 flags, uintptr_t context) {
    if (refused(flags))
        return fail(50);
    // Requests always use HTTP/1.1, as WinINet does with default settings.
    const u16 *known = L"HTTP/1.";
    for (u32 i = 0; version && *version && i < 7; i++)
        if (version[i] != known[i])
            return fail(50);
    u16 *target;
    if (path_target(path, &target))
        return fail(8);
    Handle r = WinHttpOpenRequest(h, verb && *verb ? verb : NULL, target ? target : path, NULL,
                                  referer && *referer ? referer : NULL, accept, flags & 0x800100);
    u32 e = GetLastError();
    free(target);
    SetLastError(e);
    return r ? set_request(r, flags, context) : 0;
}
Handle WIN(HttpOpenRequestA, 32)
    HttpOpenRequestA(Handle h, const char *verb, const char *path, const char *version, const char *referer,
                     const char *const *accept, u32 flags, uintptr_t context) {
    const char *input[4] = {verb, path, version, referer};
    u16 *s[37];
    u32 err = 0, count = 0;
    for (u32 i = 0; i < 36; i++) {
        const char *v = i < 4 ? input[i] : accept ? accept[i - 4] : NULL;
        if (!v && i >= 4)
            break;
        u32 n = UINT32_MAX;
        s[i] = NULL;
        if (v && !(s[i] = widen_ascii(v, &n, i < 4 ? 16385 : 4097))) {
            err = 87;
            break;
        }
        count++;
        if (i == 35 && accept[32])
            err = 87;
    }
    s[count] = NULL;
    Handle r = 0;
    if (!err && !(r = HttpOpenRequestW(h, s[0], s[1], s[2], s[3], (const u16 *const *)(s + 4), flags, context)))
        err = GetLastError();
    for (u32 i = 0; i < count; i++)
        free(s[i]);
    return r ? r : fail(err);
}
int WIN(HttpAddRequestHeadersW, 16) HttpAddRequestHeadersW(Handle h, const u16 *headers, u32 n, u32 flags) {
    return WinHttpAddRequestHeaders(h, headers, n, flags);
}
int WIN(HttpAddRequestHeadersA, 16) HttpAddRequestHeadersA(Handle h, const char *headers, u32 n, u32 flags) {
    u16 *text = widen_ascii(headers, &n, MAX_HEADERS + 1);
    if (!text)
        return fail(87);
    int ok = WinHttpAddRequestHeaders(h, text, n, flags);
    u32 err = GetLastError();
    free(text);
    return ok ? 1 : fail(err);
}
int WIN(HttpSendRequestW, 20)
    HttpSendRequestW(Handle h, const u16 *headers, u32 n, const void *body, u32 size) {
    if (n == UINT32_MAX && headers)
        return fail(87);
    return submit(h, headers, headers ? n : 0, body, body ? size : 0, 0, 0, API_INTERNET);
}
int WIN(HttpSendRequestA, 20)
    HttpSendRequestA(Handle h, const char *headers, u32 n, const void *body, u32 size) {
    u16 *text = headers && n ? widen_ascii(headers, &n, MAX_HEADERS + 1) : NULL;
    if (headers && n && !text)
        return fail(87);
    int ok = submit(h, text, text ? n : 0, body, body ? size : 0, 0, 0, API_INTERNET);
    u32 err = GetLastError();
    free(text);
    return ok ? 1 : fail(err);
}
typedef struct Buffers {
    u32 size;
    struct Buffers *next;
    const void *header;
    u32 header_length, header_total;
    void *buffer;
    u32 length, total, offset_low, offset_high;
} Buffers;
_Static_assert(sizeof(Buffers) == (sizeof(void *) == 4 ? 40 : 56), "INTERNET_BUFFERS");
int WIN(HttpSendRequestExW, 20)
    HttpSendRequestExW(Handle h, const Buffers *in, Buffers *out, u32 flags, uintptr_t context) {
    (void)flags;
    if (out || (in && (in->size != sizeof *in || in->next)))
        return fail(87);
    if (!in)
        return submit(h, NULL, 0, NULL, 0, 0, context, API_SEND);
    return submit(h, in->header, in->header ? in->header_length : 0, in->buffer, in->buffer ? in->length : 0,
                  in->total, context, API_SEND);
}
int WIN(HttpSendRequestExA, 20)
    HttpSendRequestExA(Handle h, const Buffers *in, Buffers *out, u32 flags, uintptr_t context) {
    if (!in || !in->header)
        return HttpSendRequestExW(h, in, out, flags, context);
    Buffers copy = *in;
    u16 *text = widen_ascii(in->header, &copy.header_length, MAX_HEADERS + 1);
    if (!text)
        return fail(87);
    copy.header = text;
    int ok = HttpSendRequestExW(h, &copy, out, flags, context);
    u32 err = GetLastError();
    free(text);
    return ok ? 1 : fail(err);
}
int WIN(InternetWriteFile, 16) InternetWriteFile(Handle h, const void *data, u32 size, u32 *written) {
    if (!written || (!data && size))
        return fail(87);
    *written = 0;
    Http *p = begin(h);
    return p ? operate(p, API_WRITE, (void *)(uintptr_t)data, size, written) : 0;
}
int WIN(HttpEndRequestW, 16) HttpEndRequestW(Handle h, Buffers *out, u32 flags, uintptr_t context) {
    (void)flags;
    if (out)
        return fail(87);
    Http *p = begin(h);
    if (!p)
        return 0;
    if (context)
        p->context = context;
    if (!p->sent || p->received || p->tx)
        return end(p, 12019);
    return operate(p, API_RECEIVE, NULL, 0, NULL);
}
int WIN(HttpEndRequestA, 16) HttpEndRequestA(Handle h, Buffers *out, u32 flags, uintptr_t context) {
    return HttpEndRequestW(h, out, flags, context);
}
int wxe_http_target(const u16 *input, u16 host[254], u16 *port, int *secure, u16 path[16385]);

Handle WIN(InternetOpenUrlW, 24)
    InternetOpenUrlW(Handle session, const u16 *url, const u16 *headers, u32 n, u32 flags, uintptr_t context) {
    if (refused(flags))
        return fail(50);
    if (!url)
        return fail(87);
    // Without headers their length has no meaning. -1 stands for a text that
    // ends with a zero.
    if (!headers)
        n = 0;
    else if (n == UINT32_MAX)
        for (n = 0; headers[n];)
            ++n;
    u16 host[254], port;
    int secure;
    u16 *path = malloc(16385 * sizeof(u16));
    if (!path)
        return fail(8);
    u32 err = wxe_http_target(url, host, &port, &secure, path);
    if (!err && !secure && (flags & 0x800000u))
        err = 12005;
    Handle connection = 0, request = 0;
    if (!err && !(connection = WinHttpConnect(session, host, port, 0)))
        err = GetLastError();
    if (connection) {
        // Request objects own a copy of the connection parameters.
        request = WinHttpOpenRequest(connection, NULL, path, NULL, NULL, NULL,
                                     (secure ? 0x800000u : 0) | (flags & 0x100));
        if (!request)
            err = GetLastError();
        WinHttpCloseHandle(connection);
    }
    free(path);
    if (!request)
        return fail(err);
    if (!set_request(request, flags, context))
        return 0;
    // An asynchronous completion delivers the handle, or closes it.
    Http *p = get(request, REQUEST);
    if (!p)
        return 0;
    p->op_handle = deferred(p);
    finish(p, 0);
    if (submit(request, headers, n, NULL, 0, 0, 0, API_INTERNET))
        return request;
    err = GetLastError();
    if (err != 997)
        WinHttpCloseHandle(request);
    return fail(err);
}
Handle WIN(InternetOpenUrlA, 24)
    InternetOpenUrlA(Handle session, const char *url, const char *headers, u32 n, u32 flags, uintptr_t context) {
    u32 count = UINT32_MAX;
    u16 *address = widen_ascii(url, &count, 16640);
    u16 *text = headers ? widen_ascii(headers, &n, MAX_HEADERS + 1) : NULL;
    Handle h = address && (!headers || text)
                   ? InternetOpenUrlW(session, address, text, headers ? n : 0, flags, context) : fail(87);
    u32 err = GetLastError();
    free(address);
    free(text);
    return h ? h : fail(err);
}

int WIN(InternetReadFile, 16) InternetReadFile(Handle h, void *data, u32 cap, u32 *done) {
    if (!done || (!data && cap))
        return fail(87);
    *done = 0;
    Http *p = begin(h);
    if (!p)
        return 0;
    if (!p->received)
        return end(p, 12019);
    if (deferred(p) && (p->remaining || p->eof)) // Finished without waiting.
        return end(p, read_core(p, data, cap, done));
    return operate(p, deferred(p) ? API_READ : API_FILL, data, cap, done);
}
int WIN(InternetQueryDataAvailable, 16)
    InternetQueryDataAvailable(Handle h, u32 *out, u32 flags, uintptr_t context) {
    (void)context;
    if (!out || flags)
        return fail(87);
    Http *p = begin(h);
    if (!p)
        return 0;
    if (!p->received)
        return end(p, 12019);
    if (deferred(p) && (p->remaining || p->eof)) {
        *out = p->remaining;
        return end(p, 0);
    }
    return operate(p, API_AVAILABLE, NULL, 0, out);
}
u32 WIN(InternetSetFilePointer, 20)
    InternetSetFilePointer(Handle h, int distance, int *high, u32 method, uintptr_t context) {
    (void)distance, (void)high, (void)method, (void)context;
    Http *p = get(h, REQUEST);
    if (p)
        finish(p, 50); // Only a cached response can be read again.
    return UINT32_MAX;
}
int WIN(HttpQueryInfoW, 20) HttpQueryInfoW(Handle h, u32 code, void *out, u32 *size, u32 *index) {
    if (!size || (code & 0x0fff0000u))
        return fail(87);
    // A custom name arrives in the output buffer. Results are not merged
    // for HTTP_QUERY_FLAG_COALESCE.
    return WinHttpQueryHeaders(h, code & ~0x10000000u, (code & 65535) == 65535 ? out : NULL, out, size, index);
}
int WIN(HttpQueryInfoA, 20) HttpQueryInfoA(Handle h, u32 code, void *out, u32 *size, u32 *index) {
    if (!size || (code & 0x0fff0000u))
        return fail(87);
    code &= ~0x10000000u;
    u16 *name = NULL;
    if ((code & 65535) == 65535) {
        u32 n = UINT32_MAX;
        if (!(name = widen_ascii(out, &n, 257)))
            return fail(87);
    }
    if (code & 0x60000000u) {
        int ok = WinHttpQueryHeaders(h, code, name, out, size, index);
        u32 err = GetLastError();
        free(name);
        return ok ? 1 : fail(err);
    }
    u32 capacity = *size < MAX_HEADERS + 1 ? *size : MAX_HEADERS + 1;
    u32 bytes = capacity * 2;
    u16 *buffer = out && capacity ? malloc(bytes) : NULL;
    if (out && capacity && !buffer) {
        free(name);
        return fail(8);
    }
    int ok = WinHttpQueryHeaders(h, code, name, buffer, &bytes, index);
    u32 err = GetLastError();
    if (ok) {
        for (u32 i = 0; i <= bytes / 2; i++)
            ((unsigned char *)out)[i] = (unsigned char)buffer[i];
    }
    if (ok || err == 122)
        *size = bytes / 2;
    free(buffer);
    free(name);
    return ok ? 1 : fail(err);
}

// Cookies for a URL. Counts are characters.
static int address(const u16 *url, char **host, char **path, int *secure) {
    u16 name[254], port, *target = malloc(16385 * sizeof(u16));
    u32 err = !target ? 8 : !url ? 87 : wxe_http_target(url, name, &port, secure, target);
    *host = err ? NULL : ascii(name, UINT32_MAX, 253, 0);
    *path = err ? NULL : ascii(target, UINT32_MAX, 16384, 0);
    free(target);
    if (*host && *path)
        return 1;
    free(*host);
    free(*path);
    return fail(err ? err : 87);
}
int WIN(InternetGetCookieExW, 24)
    InternetGetCookieExW(const u16 *url, const u16 *name, u16 *data, u32 *size, u32 flags, void *reserved) {
    if (!size || reserved)
        return fail(87);
    char *host, *path;
    int secure;
    if (!address(url, &host, &path, &secure))
        return 0;
    char *only = name && *name ? ascii(name, UINT32_MAX, 4096, 0) : NULL;
    // Without INTERNET_COOKIE_HTTPONLY such cookies stay hidden.
    char *text = name && *name && !only ? NULL : cookies_for(0, host, path, secure, !(flags & 0x2000), only);
    free(host);
    free(path);
    free(only);
    if (!text)
        return fail(259); // ERROR_NO_MORE_ITEMS
    u32 n = (u32)length(text) + 1, fits = data && *size >= n;
    *size = n;
    for (u32 i = 0; fits && i < n; i++)
        data[i] = (unsigned char)text[i];
    free(text);
    return !data || fits ? 1 : fail(122);
}
int WIN(InternetGetCookieW, 16) InternetGetCookieW(const u16 *url, const u16 *name, u16 *data, u32 *size) {
    return InternetGetCookieExW(url, name, data, size, 0, NULL);
}
u32 WIN(InternetSetCookieExW, 20)
    InternetSetCookieExW(const u16 *url, const u16 *name, const u16 *data, u32 flags, uintptr_t reserved) {
    (void)reserved; // A P3P policy is not evaluated.
    char *host, *path;
    int secure;
    if (!data)
        return (u32)fail(87);
    if (!address(url, &host, &path, &secure))
        return 0;
    char *key = name && *name ? ascii(name, UINT32_MAX, 4096, 0) : NULL, *value = ascii(data, UINT32_MAX, 8192, 0);
    size_t a = length(key), b = length(value);
    char *text = value && (key || !name || !*name) ? malloc(a + b + 2) : NULL;
    int ok = 0;
    if (text) {
        __builtin_memcpy(text, key, a);
        if (a)
            text[a++] = '=';
        __builtin_memcpy(text + a, value, b + 1);
        // Script may not create or replace an HttpOnly cookie.
        ok = store_cookie(0, host, path, secure, !(flags & 0x2000), text, (u32)(a + b));
    }
    free(key);
    free(value);
    free(text);
    free(host);
    free(path);
    if (!ok)
        SetLastError(87);
    return ok ? 1 : 5; // COOKIE_STATE_ACCEPT, COOKIE_STATE_REJECT
}
int WIN(InternetSetCookieW, 12) InternetSetCookieW(const u16 *url, const u16 *name, const u16 *data) {
    return InternetSetCookieExW(url, name, data, 0, 0) == 1;
}

int WIN(InternetGetLastResponseInfoW, 12) InternetGetLastResponseInfoW(u32 *error, u16 *text, u32 *size) {
    if (!error || !size)
        return fail(87);
    if (text && *size)
        *text = 0;
    *error = *size = 0; // Only FTP servers send such text.
    return 1;
}
// There is no dialog. Report a problem that needs one as cancelled.
u32 WIN(InternetErrorDlg, 20) InternetErrorDlg(Handle window, Handle h, u32 error, u32 flags, void **data) {
    (void)window, (void)data;
    if (!error && h && (flags & 1)) { // FILTER_FOR_ERRORS
        Http *p = get(h, REQUEST);
        if (!p)
            return 6;
        error = p->received && (p->status == 401 || p->status == 407);
        finish(p, 0);
    }
    return error ? 1223 : 0;
}
u32 __stdcall UrlCanonicalizeW(const u16 *, u16 *, u32 *, u32);
int WIN(InternetCanonicalizeUrlW, 16)
    InternetCanonicalizeUrlW(const u16 *url, u16 *out, u32 *size, u32 flags) {
    // The flags match UrlCanonicalize, except that ICU_NO_ENCODE has the
    // opposite meaning of URL_ESCAPE_UNSAFE.
    u32 hr = UrlCanonicalizeW(url, out, size, flags ^ 0x20000000);
    return hr == 0x80004003 ? fail(122) : hr ? fail(87) : 1;
}
// InternetConnect opens no FTP or Gopher session, so any valid handle has
// the wrong type for these functions.
static int no_transfer(Handle h) {
    Http *p = get(h, 0);
    return p ? finish(p, 12018) : 0;
}
#define N uintptr_t
#define FTP(ret, name, bytes, ...) \
    ret WIN(name##W, bytes) name##W(Handle h, ##__VA_ARGS__) { return no_transfer(h); } \
    ret WIN(name##A, bytes) name##A(Handle h, ##__VA_ARGS__) { return no_transfer(h); }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
FTP(int, FtpCommand, 24, N a, N b, N c, N d, N e)
FTP(int, FtpCreateDirectory, 8, N a)
FTP(int, FtpDeleteFile, 8, N a)
FTP(Handle, FtpFindFirstFile, 20, N a, N b, N c, N d)
FTP(int, FtpGetCurrentDirectory, 12, N a, N b)
FTP(int, FtpGetFile, 28, N a, N b, N c, N d, N e, N f)
FTP(Handle, FtpOpenFile, 20, N a, N b, N c, N d)
FTP(int, FtpPutFile, 20, N a, N b, N c, N d)
FTP(int, FtpRemoveDirectory, 8, N a)
FTP(int, FtpRenameFile, 12, N a, N b)
FTP(int, FtpSetCurrentDirectory, 8, N a)
FTP(int, InternetFindNextFile, 8, N a)
FTP(Handle, GopherFindFirstFile, 24, N a, N b, N c, N d, N e)
FTP(int, GopherGetAttribute, 32, N a, N b, N c, N d, N e, N f, N g)
FTP(Handle, GopherOpenFile, 20, N a, N b, N c, N d)
int WIN(GopherCreateLocatorW, 28) GopherCreateLocatorW(N a, N b, N c, N d, N e, N f, N g) { return fail(50); }
#pragma clang diagnostic pop
#undef FTP
#undef N
