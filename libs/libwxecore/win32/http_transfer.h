// SPDX-License-Identifier: MIT
// Network operations of the WinHTTP objects in http.c. Each core runs with
// Http.pending claimed: on the caller's thread for a synchronous session,
// on the request's own thread for WINHTTP_FLAG_ASYNC.
enum { ASYNC = 0x10000000 };
enum { API_RECEIVE = 1, API_AVAILABLE, API_READ, API_WRITE, API_SEND };
typedef struct {
    uintptr_t api;
    u32 error;
} AsyncResult;
_Static_assert(sizeof(AsyncResult) == 2 * sizeof(void *), "WINHTTP_ASYNC_RESULT");

static void notice(Http *p, u32 event, void *data, u32 n) {
    if (p->notify && (p->mask & event))
        p->notify(p->id, p->context, event, data, n);
}
static int write_all(Handle fd, const void *data, u32 bytes) {
    const unsigned char *src = data;
    while (bytes) {
        u32 n = 0;
        if (!WriteFile(fd, src, bytes, &n, NULL) || !n || n > bytes)
            return 0;
        src += n;
        bytes -= n;
    }
    return 1;
}
static int read_all(Handle fd, void *data, u32 bytes) {
    unsigned char *dst = data;
    while (bytes) {
        u32 n = 0;
        if (!ReadFile(fd, dst, bytes, &n, NULL) || !n || n > bytes)
            return 0;
        dst += n;
        bytes -= n;
    }
    return 1;
}
static void finish_body(Http *p) {
    if (p->tx)
        CloseHandle(p->tx);
    p->tx = 0;
}
static int start(Http *p, const void *data, u32 count) {
    if (p->access != 1) {
        Config cfg;
        if (WinHttpGetIEProxyConfigForCurrentUser(&cfg)) {
            int need = cfg.url || cfg.proxy;
            GlobalFree(cfg.url);
            GlobalFree(cfg.proxy);
            GlobalFree(cfg.bypass);
            if (need)
                return 50;
        } else if (GetLastError() != 2)
            return 12078;
    }
    Handle in, tx, rx, out;
    if (!CreatePipe(&in, &tx, NULL, 0))
        return 8;
    if (!CreatePipe(&rx, &out, NULL, 0)) {
        CloseHandle(in);
        CloseHandle(tx);
        return 8;
    }
    u32 tid = WxeHttpStart((u32)in, (u32)out);
    CloseHandle(in);
    CloseHandle(out);
    u32 secure = (p->flags & 0x800000) != 0, extra = (u32)length(p->authorization);
    u32 info[] = {0x31504857,
                  (u32)length(p->host),
                  p->port  ? p->port
                  : secure ? 443u
                           : 80u,
                  secure,
                  (u32)length(p->method),
                  (u32)length(p->path),
                  (u32)length(p->headers) + extra,
                  p->total,
                  p->timeouts[0],
                  p->timeouts[1],
                  p->timeouts[2],
                  p->timeouts[3]};
    int ok = tid && write_all(tx, info, sizeof info) && write_all(tx, p->host, info[1]) &&
             write_all(tx, p->method, info[4]) && write_all(tx, p->path, info[5]) &&
             write_all(tx, p->headers, info[6] - extra) && write_all(tx, p->authorization, extra) &&
             write_all(tx, data, count);
    p->tx = tx;
    p->rx = rx;
    p->written = count;
    if (!ok) {
        hang_up(p);
        return tid ? 12030 : 5;
    }
    if (count == p->total)
        finish_body(p);
    p->sent = 1;
    return 0;
}
static u32 send_core(Http *p, const void *body, u32 size) {
    if (!progress(p, INET_SENDING, NULL, 0))
        return 12017; // ERROR_INTERNET_OPERATION_CANCELLED
    // A 307 or 308 redirect repeats the body after the caller released it.
    free(p->saved);
    p->saved = NULL;
    p->saved_size = 0;
    if (size && size == p->total && p->redirect && !(p->disabled & 2)) {
        if (!(p->saved = malloc(size)))
            return 8;
        __builtin_memcpy(p->saved, body, size);
        p->saved_size = size;
    }
    notice(p, 0x10, NULL, 0);
    u32 e = (u32)start(p, body, size);
    if (!e)
        notice(p, 0x20, &size, sizeof size);
    return e;
}
static u32 write_core(Http *p, const void *data, u32 size) {
    if (!p->tx)
        return 12019;
    if (size > p->total - p->written)
        return 87;
    if (!write_all(p->tx, data, size))
        return 12030;
    p->written += size;
    if (p->written == p->total)
        finish_body(p);
    return 0;
}
static u32 one_response(Http *p) {
    u32 error = 0, n = 0;
    if (!read_all(p->rx, &error, 4) || error)
        return error ? error : 12030;
    if (!read_all(p->rx, &p->status, 4) || !read_all(p->rx, &n, 4) || n > MAX_HEADERS || !n)
        return 12152;
    char *raw = malloc(n + 1);
    if (!raw)
        return 8;
    if (!read_all(p->rx, raw, n)) {
        free(raw);
        return 12030;
    }
    raw[n] = 0;
    free(p->response);
    p->response = raw;
    notice(p, 0x80, &n, sizeof n);
    return progress(p, INET_RECEIVED, &n, sizeof n) ? 0 : 12017;
}
static u32 receive_core(Http *p) {
    if (!p->sent || p->received || !p->rx || p->tx)
        return 12019;
    if (!progress(p, INET_RECEIVING, NULL, 0))
        return 12017;
    for (u32 hops = 0;; hops++) {
        notice(p, 0x40, NULL, 0);
        u32 e = one_response(p), n = 0;
        if (e)
            return e;
        u32 code = p->status;
        const char *challenge = header(p->response, "WWW-Authenticate", 0, &n);
        if (code == 302 && p->passport && challenge && n >= 11 && same("Passport1.4", challenge, 11)) {
            // The passport challenge is an authentication request.
            p->status = 401;
            __builtin_memcpy(p->response + 9, "401", 3);
            break;
        }
        if ((code != 301 && code != 302 && code != 303 && code != 307 && code != 308) ||
            !p->redirect || (p->disabled & 2))
            break;
        const char *target = header(p->response, "Location", 0, &n);
        if (!target || !n)
            break;
        // The default policy returns a redirect from HTTPS to HTTP.
        if (p->redirect == 2 && (p->flags & 0x800000) && n > 7 && same("http://", target, 7))
            break;
        if (hops == p->redirects)
            return 12156; // ERROR_HTTP_REDIRECT_FAILED
        int repeat = code == 307 || code == 308;
        if (repeat && p->total && !p->saved)
            return 12032; // ERROR_WINHTTP_RESEND_REQUEST
        if ((e = locate(p, target, n)))
            return e;
        if (!repeat && !same(p->method, "GET", 3) && !same(p->method, "HEAD", 4) &&
            (code == 303 || same(p->method, "POST", 4))) {
            char *get_method = duplicate("GET");
            if (!get_method)
                return 8;
            free(p->method);
            p->method = get_method;
            discard(p->headers, "Content-Type");
            free(p->saved);
            p->saved = NULL;
            p->saved_size = p->total = 0;
        }
        char *url = request_url(p);
        u32 count = UINT32_MAX;
        u16 *wide = url ? widen_ascii(url, &count, MAX_HEADERS) : NULL;
        free(url);
        if (!wide)
            return 8;
        notice(p, 0x4000, wide, count + 1);
        free(wide);
        if (p->closed)
            return 12017;
        hang_up(p);
        if ((e = (u32)start(p, p->saved, p->saved_size)))
            return e;
    }
    p->remaining = 0;
    p->eof = 0;
    p->received = 1;
    return 0;
}
static u32 available(Http *p) {
    if (!p->received)
        return 12019;
    if (!p->remaining && !p->eof) {
        u32 count;
        if (!read_all(p->rx, &count, 4) || count > 8192)
            return 12030;
        if (!count) {
            p->eof = 1;
            CloseHandle(p->rx);
            p->rx = 0;
        }
        p->remaining = count;
    }
    return 0;
}
static u32 read_core(Http *p, void *data, u32 cap, u32 *done) {
    u32 e = available(p), n = p->remaining < cap ? p->remaining : cap;
    if (e)
        return e;
    if (!read_all(p->rx, data, n))
        return 12030;
    p->remaining -= n;
    *done = n;
    return 0;
}
static u32 perform(Http *p, u32 op, void *data, u32 size, u32 *n) {
    switch (op) {
    case API_SEND:
        return send_core(p, data, size);
    case API_RECEIVE:
        return receive_core(p);
    case API_AVAILABLE: {
        u32 e = available(p);
        *n = p->remaining;
        return e;
    }
    case API_READ:
        return read_core(p, data, size, n);
    default:
        *n = size;
        return write_core(p, data, size);
    }
}
// Release the operation before the callback, which may start the next one.
static void announce(Http *p, u32 op, u32 error, void *data, u32 n) {
    static const u32 events[] = {0, 0x20000, 0x40000, 0x80000, 0x100000, 0x400000};
    enter();
    Notify cb = p->notify;
    u32 mask = p->mask, flags = 0x80000000u; // SECURITY_CHANNEL_ERROR
    uintptr_t context = p->context;
    Handle id = p->id;
    p->calls++;
    leave();
    drop(p, &p->pending);
    if (cb && error) {
        AsyncResult result = {op, error};
        if (error == 12175 && (mask & 0x10000))
            cb(id, context, 0x10000, &flags, sizeof flags);
        if ((p->flags & ASYNC) && (mask & 0x200000))
            cb(id, context, 0x200000, &result, sizeof result);
    } else if (cb && (mask & events[op])) {
        int count = op == API_AVAILABLE || op == API_WRITE;
        cb(id, context, events[op], count ? (void *)&n : op == API_READ ? data : NULL,
           count ? sizeof n : op == API_READ ? n : 0);
    }
    drop(p, &p->calls);
}
static u32 __stdcall request_thread(void *parameter) {
    Http *p = parameter;
    for (int closing = 0;;) {
        // Once closed, wait only for claims held by other threads.
        if (closing)
            Sleep(0);
        else
            WaitForSingleObject(p->wake, UINT32_MAX);
        enter();
        u32 op = p->op;
        p->op = 0;
        closing = p->closed;
        int last = closing && !op && !p->busy && !p->pending && !p->calls;
        leave();
        if (last)
            break;
        if (op) {
            u32 n = 0;
            void *data = p->op_data;
            u32 error = closing ? 12017 : perform(p, op, data, p->op_size, &n);
            announce(p, op, p->closed ? 12017 : error, data, n);
        }
    }
    dispose(p);
    return 0;
}
// The caller has claimed the operation with begin().
static int operate(Http *p, u32 op, void *data, u32 size, u32 *n) {
    if (!(p->flags & ASYNC)) {
        u32 count = 0, e = perform(p, op, data, size, &count);
        if (n && !e)
            *n = count;
        announce(p, op, e, data, count);
        return e ? fail(e) : 1;
    }
    if (!p->threaded) {
        if (!p->wake)
            p->wake = CreateEventW(NULL, 0, 0, NULL);
        enter();
        int closed = p->closed;
        p->threaded = p->wake && !closed;
        leave();
        if (!p->threaded)
            return end(p, closed ? 12017 : 8);
        Handle thread = CreateThread(NULL, 0, request_thread, p, 0, NULL);
        if (!thread) {
            enter();
            p->threaded = 0;
            leave();
            return end(p, 8);
        }
        CloseHandle(thread);
    }
    p->op_data = data;
    p->op_size = size;
    enter();
    p->op = op;
    SetEvent(p->wake);
    leave();
    return 1;
}
int WIN(WinHttpSendRequest, 28) WinHttpSendRequest(Handle h, const u16 *headers, u32 n, const void *body,
                                                   u32 size, u32 total, uintptr_t ctx) {
    if ((!body && size) || (!headers && n) || (total && size > total) || total > 16777216 || size > 16777216)
        return fail(87);
    if (headers && n && !WinHttpAddRequestHeaders(h, headers, n, ADD))
        return 0;
    Http *p = begin(h);
    if (!p)
        return 0;
    if (p->sent && !p->received)
        return end(p, 12019);
    // The same request may be sent again, for example with credentials.
    hang_up(p);
    p->sent = p->received = p->eof = 0;
    p->remaining = 0;
    if (ctx)
        p->context = ctx;
    // The worker writes Content-Length itself. An explicit field gives the
    // size of a body that follows through WinHttpWriteData.
    u32 digits = 0;
    const char *field = header(p->headers, "Content-Length", 0, &digits);
    if (field) {
        u32 value = 0;
        for (u32 i = 0; i < digits; i++) {
            u32 digit = (u32)field[i] - '0';
            if (digit > 9 || (value = value * 10 + digit) > 16777216)
                return end(p, 87);
        }
        discard(p->headers, "Content-Length");
        if (!total)
            total = value;
    }
    p->total = total > size ? total : size;
    return operate(p, API_SEND, (void *)(uintptr_t)body, size, NULL);
}
int WIN(WinHttpWriteData, 16) WinHttpWriteData(Handle h, const void *data, u32 size, u32 *written) {
    if (!data && size)
        return fail(87);
    if (written)
        *written = 0;
    Http *p = begin(h);
    if (!p)
        return 0;
    if (!written && !(p->flags & ASYNC))
        return end(p, 87);
    return operate(p, API_WRITE, (void *)(uintptr_t)data, size, written);
}
int WIN(WinHttpReceiveResponse, 8) WinHttpReceiveResponse(Handle h, void *reserved) {
    if (reserved)
        return fail(87);
    Http *p = begin(h);
    if (!p)
        return 0;
    if (!p->sent || p->received || p->tx)
        return end(p, 12019);
    return operate(p, API_RECEIVE, NULL, 0, NULL);
}
int WIN(WinHttpQueryDataAvailable, 8) WinHttpQueryDataAvailable(Handle h, u32 *out) {
    Http *p = begin(h);
    if (!p)
        return 0;
    if (!out && !(p->flags & ASYNC))
        return end(p, 87);
    if (!p->received)
        return end(p, 12019);
    return operate(p, API_AVAILABLE, NULL, 0, out);
}
int WIN(WinHttpReadData, 16) WinHttpReadData(Handle h, void *data, u32 cap, u32 *done) {
    if (!data && cap)
        return fail(87);
    if (done)
        *done = 0;
    Http *p = begin(h);
    if (!p)
        return 0;
    if (!done && !(p->flags & ASYNC))
        return end(p, 87);
    if (!p->received)
        return end(p, 12019);
    return operate(p, API_READ, data, cap, done);
}
static void no_redirect(Handle h) {
    Http *p = get(h, REQUEST);
    if (p) {
        p->disabled |= 2;
        finish(p, 0);
    }
}

// WINHTTP_QUERY_*, indexed by number. Entries without a name are handled
// separately or are not header fields.
static const char *const fields[] = {
    "MIME-Version", "Content-Type", "Content-Transfer-Encoding", "Content-ID", "Content-Description",
    "Content-Length", "Content-Language", "Allow", "Public", "Date", "Expires", "Last-Modified",
    "Message-ID", "URI", "Derived-From", "Cost", "Link", "Pragma", NULL, NULL, NULL, NULL, NULL,
    "Connection", "Accept", "Accept-Charset", "Accept-Encoding", "Accept-Language", "Authorization",
    "Content-Encoding", "Forwarded", "From", "If-Modified-Since", "Location", "Orig-URI", "Referer",
    "Retry-After", "Server", "Title", "User-Agent", "WWW-Authenticate", "Proxy-Authenticate",
    "Accept-Ranges", "Set-Cookie", "Cookie", NULL, "Refresh", "Content-Disposition", "Age",
    "Cache-Control", "Content-Base", "Content-Location", "Content-MD5", "Content-Range", "ETag", "Host",
    "If-Match", "If-None-Match", "If-Range", "If-Unmodified-Since", "Max-Forwards",
    "Proxy-Authorization", "Range", "Transfer-Encoding", "Upgrade", "Vary", "Via", "Warning", "Expect",
    "Proxy-Connection", "Unless-Modified-Since"};
static int number(const char *s, u32 n, u32 *at, u32 *out) {
    u32 v = 0, i = *at;
    while (i < n && s[i] >= '0' && s[i] <= '9' && v < 100000)
        v = v * 10 + (u32)(s[i++] - '0');
    int ok = i != *at;
    *at = i;
    *out = v;
    return ok;
}
// RFC 9110 section 5.6.7: "Sun, 06 Nov 1994 08:49:37 GMT" as SYSTEMTIME.
static int http_date(const char *s, u32 n, u16 out[8]) {
    static const char days[] = "SunMonTueWedThuFriSat", months[] = "JanFebMarAprMayJunJulAugSepOctNovDec";
    u32 day = 0, month = 0, v[5], i = 5;
    if (n < 29 || s[3] != ',' || s[4] != ' ')
        return 0;
    while (day < 7 && __builtin_memcmp(days + day * 3, s, 3))
        day++;
    if (!number(s, n, &i, &v[0]) || s[i++] != ' ' || i + 4 > n)
        return 0;
    while (month < 12 && __builtin_memcmp(months + month * 3, s + i, 3))
        month++;
    i += 4;
    for (u32 k = 1; k < 5; k++) {
        if (!number(s, n, &i, &v[k]) || i >= n || s[i] != (k == 1 || k == 4 ? ' ' : ':'))
            return 0;
        i++;
    }
    if (day == 7 || month == 12 || !v[0] || v[0] > 31 || v[2] > 23 || v[3] > 59 || v[4] > 60)
        return 0;
    const u16 time[8] = {(u16)v[1], (u16)(month + 1), (u16)day, (u16)v[0], (u16)v[2], (u16)v[3], (u16)v[4], 0};
    __builtin_memcpy(out, time, sizeof time);
    return 1;
}
int WIN(WinHttpQueryHeaders, 24)
    WinHttpQueryHeaders(Handle h, u32 code, const u16 *name, void *out, u32 *size, u32 *index) {
    enum { NUMBER = 0x20000000, TIME = 0x40000000 };
    u32 id = code & 65535, form = code & (NUMBER | TIME);
    if (!size || (code & 0x1fff0000u) || form == (NUMBER | TIME))
        return fail(87);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    int request = (code & 0x80000000u) != 0; // FLAG_REQUEST_HEADERS
    if (!request && !p->received)
        return finish(p, 12019);
    u32 item = index ? *index : 0, n = 0;
    const char *block = request ? p->headers : p->response, *value = NULL;
    char *text = NULL;
    if (id == 65535) {
        text = ascii(name, UINT32_MAX, 256, 0);
        if (!text)
            return finish(p, 87);
        value = header(block, text, item, &n);
    } else if (id < sizeof fields / sizeof *fields && fields[id])
        value = header(block, fields[id], item, &n);
    else if (item)
        value = NULL;
    else if (id == 45) {
        value = p->method;
        n = (u32)length(value);
    } else if (!request && id == 18) {
        value = p->response;
        n = 8;
    } else if (!request && id == 19) {
        value = p->response + 9;
        n = 3;
    } else if (!request && id == 20) {
        value = p->response + 12;
        while (*value == ' ')
            value++;
        while (value[n] && value[n] != '\r')
            n++;
    } else if (id == 21 || id == 22) {
        n = (u32)length(block);
        value = block;
        if (id == 21 && value) { // Each line ends in NUL, not CR LF.
            if (!(text = malloc(n + 1)))
                return finish(p, 8);
            u32 count = 0;
            for (u32 i = 0; i < n; i++)
                if (block[i] == '\r' && block[i + 1] == '\n') {
                    if (count && !text[count - 1])
                        break;
                    text[count++] = 0;
                    i++;
                } else
                    text[count++] = block[i];
            value = text;
            n = count;
        }
    } else if (id > 70) {
        return finish(p, 87);
    }
    u32 err = 0;
    if (!value)
        err = 12150;
    else if (form == NUMBER) {
        u32 v = 0;
        if (!n)
            err = 12152;
        for (u32 i = 0; !err && i < n; i++) {
            u32 digit = (u32)value[i] - '0';
            if (digit > 9 || v > (UINT32_MAX - digit) / 10)
                err = 12152;
            else
                v = v * 10 + digit;
        }
        if (!err)
            err = copy_out(&v, 4, out, size);
    } else if (form == TIME) {
        u16 time[8];
        err = http_date(value, n, time) ? copy_out(time, sizeof time, out, size) : 12152;
    } else
        err = wide_out(value, n, out, size);
    free(text);
    if (!err && index)
        (*index)++;
    return finish(p, err);
}

// Authentication. Challenges are reported as sent. Only Basic can be
// answered; there is no NTLM, Negotiate, Digest or Passport client.
static u32 scheme_at(const char *s, u32 n) {
    static const struct {
        const char *name;
        u32 id, size;
    } known[] = {{"Basic", 1, 5}, {"NTLM", 2, 4}, {"Passport1.4", 4, 11}, {"Digest", 8, 6}, {"Negotiate", 16, 9}};
    for (u32 i = 0; i < 5; i++)
        if (n >= known[i].size && same(known[i].name, s, known[i].size) &&
            (n == known[i].size || s[known[i].size] == ' ' || s[known[i].size] == ','))
            return known[i].id;
    return 0;
}
int WIN(WinHttpQueryAuthSchemes, 16)
    WinHttpQueryAuthSchemes(Handle h, u32 *supported, u32 *first, u32 *target) {
    if (!supported || !first || !target)
        return fail(87);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    if (!p->received)
        return finish(p, 12019);
    u32 all = 0, top = 0, n = 0;
    int proxy = p->status == 407;
    const char *value;
    for (u32 i = 0; (p->status == 401 || proxy) &&
                    (value = header(p->response, proxy ? "Proxy-Authenticate" : "WWW-Authenticate", i, &n));
         i++)
        for (u32 at = 0, quoted = 0; at < n; at++) {
            if (value[at] == '"')
                quoted = !quoted;
            if (quoted || (at && value[at - 1] != ',' && value[at - 1] != ' '))
                continue;
            u32 id = scheme_at(value + at, n - at);
            all |= id;
            if (!top)
                top = id;
        }
    if (!all)
        return finish(p, 4317); // ERROR_INVALID_OPERATION
    *supported = all;
    *first = top;
    *target = proxy ? 1 : 0;
    return finish(p, 0);
}
int WIN(WinHttpSetCredentials, 24)
    WinHttpSetCredentials(Handle h, u32 target, u32 scheme, const u16 *user, const u16 *password, void *params) {
    static const char digits[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    if (params || target > 1 || !scheme || (scheme & (scheme - 1)) || scheme > 16)
        return fail(87);
    if (target || scheme != 1)
        return fail(50);
    if (!user || !password)
        return fail(87);
    Http *p = get(h, REQUEST);
    if (!p)
        return 0;
    char *a = ascii(user, UINT32_MAX, 256, 0), *b = ascii(password, UINT32_MAX, 4096, 0);
    size_t m = length(a), n = m + 1 + length(b);
    static const char prefix[] = "Authorization: Basic ";
    char *line = a && b ? malloc(sizeof prefix + (n + 2) / 3 * 4 + 3) : NULL;
    if (line) {
        size_t out = sizeof prefix - 1;
        __builtin_memcpy(line, prefix, out);
#define AT(i) ((u32)(unsigned char)((i) < m ? a[i] : (i) == m ? ':' : (i) < n ? b[(i) - m - 1] : 0))
        for (size_t i = 0; i < n; i += 3) {
            u32 bits = AT(i) << 16 | AT(i + 1) << 8 | AT(i + 2);
            line[out++] = digits[bits >> 18];
            line[out++] = digits[bits >> 12 & 63];
            line[out++] = i + 1 < n ? digits[bits >> 6 & 63] : '=';
            line[out++] = i + 2 < n ? digits[bits & 63] : '=';
        }
#undef AT
        line[out++] = '\r';
        line[out++] = '\n';
        line[out] = 0;
        free(p->authorization);
        p->authorization = line;
        discard(p->headers, "Authorization");
    }
    free(a);
    free(b);
    return finish(p, line ? 0 : 87);
}

// There is no WPAD lookup and no script engine for proxy configuration.
// Report exactly that. Callers then use a direct connection.
typedef struct {
    u32 flags, detect;
    const u16 *url;
    void *reserved;
    u32 reserved_flags;
    int logon;
} AutoProxy;
typedef struct {
    u32 access;
    u16 *proxy, *bypass;
} ProxyInfo;
int WIN(WinHttpGetProxyForUrl, 16)
    WinHttpGetProxyForUrl(Handle h, const u16 *url, AutoProxy *options, ProxyInfo *out) {
    if (!url || !*url || !options || !out || !(options->flags & 3) || options->reserved ||
        ((options->flags & 1) && !options->detect) || ((options->flags & 2) && (!options->url || !*options->url)))
        return fail(87);
    Http *p = get(h, SESSION);
    if (!p)
        return 0;
    *out = (ProxyInfo){1, NULL, NULL};
    // ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT, ERROR_WINHTTP_AUTODETECTION_FAILED
    return finish(p, (options->flags & 2) ? 12167 : 12180);
}
