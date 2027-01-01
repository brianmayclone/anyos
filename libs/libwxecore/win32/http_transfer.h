// SPDX-License-Identifier: MIT
// Network operations of the WinHTTP objects in http.c. Each core runs with
// Http.pending claimed: on the caller's thread for a synchronous session,
// on the request's own thread for WINHTTP_FLAG_ASYNC.
enum { ASYNC = 0x10000000 };
enum { API_RECEIVE = 1, API_AVAILABLE, API_READ, API_WRITE, API_SEND,
       // WinINet: fill the whole buffer, and send together with receive.
       API_FILL, API_INTERNET };
typedef struct {
    uintptr_t api;
    u32 error;
} AsyncResult;
_Static_assert(sizeof(AsyncResult) == 2 * sizeof(void *), "WINHTTP_ASYNC_RESULT");

// WinINet runs a call without a context synchronously in every session.
static int deferred(const Http *p) { return (p->flags & ASYNC) && (!p->internet || p->context); }
static u32 challenges(const Http *p, u32 *first);
static u32 authorize(Http *p, const char *user, const char *password);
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
// The whole body is written. The helper takes the end of this pipe as a sign
// that nobody waits for the answer, so it stays open.
static void finish_body(Http *p) {
    p->spare = p->tx;
    p->tx = 0;
}
#include "http_pool.h"
static int helper(Handle *tx, Handle *rx, u32 *tid) {
    Handle in, out;
    if (!CreatePipe(&in, tx, NULL, 0))
        return 0;
    if (!CreatePipe(rx, &out, NULL, 0)) {
        CloseHandle(in);
        CloseHandle(*tx);
        return 0;
    }
    *tid = WxeHttpStart((u32)in, (u32)out);
    CloseHandle(in);
    CloseHandle(out);
    return 1;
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
    u32 secure = (p->flags & 0x800000) != 0, extra = (u32)length(p->authorization), skip = 0;
    char *jar = (p->disabled & 1) || header(p->headers, "Cookie", 0, &skip)
                    ? NULL : cookies_for(p->jar, p->host, p->path, (int)secure, 0, NULL);
    if (jar)
        extra += (u32)length(jar) + 10;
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
                  p->timeouts[3],
                  p->whole};
    int ok = 0, warm = pool_take(p, info[2], (int)secure, &p->tx, &p->rx);
    u32 tid = 1;
    do {
        // A kept helper may just have ended. Then a new one gets the request.
        if (!warm && !helper(&p->tx, &p->rx, &tid)) {
            p->tx = p->rx = 0;
            free(jar);
            return 8;
        }
        Handle tx = p->tx;
        ok = tid && write_all(tx, info, sizeof info) && write_all(tx, p->host, info[1]) &&
             write_all(tx, p->method, info[4]) && write_all(tx, p->path, info[5]) &&
             write_all(tx, p->headers, info[6] - extra) &&
             write_all(tx, p->authorization, (u32)length(p->authorization)) &&
             (!jar || (write_all(tx, "Cookie: ", 8) && write_all(tx, jar, (u32)length(jar)) &&
                       write_all(tx, "\r\n", 2))) &&
             write_all(tx, data, count);
        if (!ok)
            hang_up(p);
    } while (!ok && warm-- > 0);
    free(jar);
    p->written = count;
    if (!ok)
        return tid ? 12030 : 5;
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
    if (size && size == p->total && (p->user || (p->redirect && !(p->disabled & 2)))) {
        if (!(p->saved = malloc(size)))
            return 8;
        __builtin_memcpy(p->saved, body, size);
        p->saved_size = size;
    }
    notice(p, 0x10, NULL, 0);
    u32 e = (u32)start(p, body, size);
    if (!e) {
        notice(p, 0x20, &size, sizeof size);
        if (!progress(p, INET_SENT, &size, sizeof size))
            e = 12017;
    }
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
// The helper names the fault of a certificate like WinINet. WinHTTP has one
// error for all of them and tells the fault to the callback.
static u32 secure_failure(Http *p, u32 error) {
    p->fault = 0x80000000u; // SECURITY_CHANNEL_ERROR
    if (p->internet)
        return error;
    switch (error) {
    case 12037: p->fault = 0x20; break; // CERT_DATE_INVALID
    case 12038: p->fault = 0x10; break; // CERT_CN_INVALID
    case 12045: p->fault = 8; break;    // INVALID_CA
    case 12169: p->fault = 2; break;    // INVALID_CERT
    case 12170: p->fault = 4; break;    // CERT_REVOKED
    default: return error;
    }
    return 12175; // ERROR_WINHTTP_SECURE_FAILURE
}
static u32 one_response(Http *p) {
    u32 error = 0, n = 0;
    if (!read_all(p->rx, &error, 4) || error)
        return error ? secure_failure(p, error) : 12030;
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
    u32 count;
    const char *cookie;
    for (u32 i = 0; !(p->disabled & 1) && (cookie = header(raw, "Set-Cookie", i, &count)); i++)
        store_cookie(p->jar, p->host, p->path, (p->flags & 0x800000) != 0, 0, cookie, count);
    notice(p, 0x80, &n, sizeof n);
    return progress(p, INET_RECEIVED, &n, sizeof n) ? 0 : 12017;
}
static u32 prepare_decoder(Http *p);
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
        // WinINet reports a redirect from HTTPS to HTTP unless told otherwise.
        if (p->internet && !(p->inet_flags & 0x8000) && (p->flags & 0x800000) && n > 7 &&
            same("http://", target, 7))
            return 12040; // ERROR_INTERNET_HTTPS_TO_HTTP_ON_REDIR
        // The default WinHTTP policy returns such a response.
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
        int alive = 1;
        if (wide) {
            notice(p, 0x4000, wide, count + 1);
            alive = progress(p, INET_REDIRECT, p->ansi ? (void *)url : wide, count + 1);
        }
        free(url);
        free(wide);
        if (!wide)
            return 8;
        if (!alive || p->closed)
            return 12017;
        hang_up(p);
        if ((e = (u32)start(p, p->saved, p->saved_size)))
            return e;
    }
    p->remaining = 0;
    p->eof = 0;
    u32 error = prepare_decoder(p);
    if (error) return error;
    p->received = 1;
    return 0;
}
// In place of a length, see http.rs and http_response.rs
#define TIMED_OUT 0xfffffffeu
#define KEPT 0xfffffffdu
static u32 next_chunk(Http *p, u32 *size) {
    u32 count;
    if (!read_all(p->rx, &count, 4))
        return 12030;
    if (count > 8192 && count != KEPT)
        return count == TIMED_OUT ? 12002 : 12030;
    if (!count || count == KEPT) {
        if (count)
            pool_give(p);
        else
            hang_up(p);
        count = 0;
    }
    *size = count;
    return 0;
}
#include "http_decode.h"
static u32 available(Http *p) {
    if (!p->received)
        return 12019;
    if (p->remaining || p->eof)
        return 0;
    if (p->decoder)
        return decode_chunk(p);
    u32 error = next_chunk(p, &p->remaining);
    if (!error && !p->remaining)
        p->eof = 1;
    return error;
}
static u32 read_core(Http *p, void *data, u32 cap, u32 *done) {
    u32 e = available(p), n = p->remaining < cap ? p->remaining : cap;
    if (e)
        return e;
    if (p->decoder && n) {
        __builtin_memcpy(data, p->decoder->output + p->decoder->offset, n);
        p->decoder->offset += n;
    } else if (n && !read_all(p->rx, data, n))
        return 12030;
    p->remaining -= n;
    *done = n;
    return 0;
}
static u32 fill_core(Http *p, void *data, u32 cap, u32 *done) {
    u32 e = 0, n = 1;
    for (*done = 0; !e && n && *done < cap; *done += n)
        e = read_core(p, (char *)data + *done, cap - *done, &n);
    return e;
}
static u32 internet_core(Http *p, const void *data, u32 size) {
    u32 first, e = send_core(p, data, size);
    if (!e)
        e = receive_core(p);
    // Answer one Basic challenge with the credentials of the handle.
    if (e || p->status != 401 || !p->user || p->authorization || (p->inet_flags & 0x40000) ||
        !(challenges(p, &first) & 1) || (p->total && !p->saved))
        return e;
    if ((e = authorize(p, p->user, p->password ? p->password : "")))
        return e;
    reset_decoder(p);
    hang_up(p);
    p->sent = p->received = p->eof = 0;
    p->remaining = 0;
    e = (u32)start(p, p->saved, p->saved_size);
    return e ? e : receive_core(p);
}
static u32 perform(Http *p, u32 op, void *data, u32 size, u32 *n) {
    *n = 0;
    switch (op) {
    case API_INTERNET:
        return internet_core(p, data, size);
    case API_FILL:
        return fill_core(p, data, size, n);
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
    static const u32 events[] = {0, 0x20000, 0x40000, 0x80000, 0x100000, 0x400000, 0, 0};
    enter();
    Notify cb = p->notify;
    u32 mask = p->mask, flags = p->fault;
    uintptr_t context = p->context;
    Handle id = p->id;
    p->calls++;
    leave();
    if (p->internet) {
        // The result is the new handle for InternetOpenUrl, otherwise a BOOL.
        AsyncResult result = {error ? 0 : p->op_handle ? id : 1, error};
        int later = deferred(p), opened = p->op_handle;
        p->op_handle = 0;
        drop(p, &p->pending);
        if (later)
            progress(p, INET_COMPLETE, &result, sizeof result);
        drop(p, &p->calls);
        if (later && opened && error)
            WinHttpCloseHandle(id);
        return;
    }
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
            u32 *out = p->op_out;
            u32 error = closing ? 12017 : perform(p, op, data, p->op_size, &n);
            if (out && !error)
                *out = n;
            announce(p, op, p->closed ? 12017 : error, data, n);
        }
    }
    dispose(p);
    return 0;
}
// The caller has claimed the operation with begin().
static int operate(Http *p, u32 op, void *data, u32 size, u32 *n) {
    if (!deferred(p)) {
        u32 count = 0, e = perform(p, op, data, size, &count);
        if (n && !e)
            *n = count;
        announce(p, op, e, data, count);
        SetLastError(e);
        return !e;
    }
    int internet = p->internet;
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
    p->op_out = internet ? n : NULL; // WinHTTP reports counts by callback only.
    enter();
    p->op = op;
    SetEvent(p->wake);
    leave();
    SetLastError(internet ? 997 : 0); // ERROR_IO_PENDING
    return !internet;
}
static int submit(Handle h, const u16 *headers, u32 n, const void *body, u32 size, u32 total, uintptr_t ctx,
                  u32 op) {
    if ((!body && size) || (!headers && n) || (total && size > total) || total > 16777216 || size > 16777216)
        return fail(87);
    if (headers && n && !WinHttpAddRequestHeaders(h, headers, n, op == API_INTERNET ? ADD | REPLACE : ADD))
        return 0;
    Http *p = begin(h);
    if (!p)
        return 0;
    if (p->sent && !p->received)
        return end(p, 12019);
    // The same request may be sent again, for example with credentials.
    reset_decoder(p);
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
    return operate(p, op, (void *)(uintptr_t)body, size, NULL);
}
int WIN(WinHttpSendRequest, 28) WinHttpSendRequest(Handle h, const u16 *headers, u32 n, const void *body,
                                                   u32 size, u32 total, uintptr_t ctx) {
    return submit(h, headers, n, body, size, total, ctx, API_SEND);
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
        err = parse_date(value, n, time) ? copy_out(time, sizeof time, out, size) : 12152;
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
static u32 challenges(const Http *p, u32 *first) {
    u32 all = 0, n = 0;
    int proxy = p->status == 407;
    const char *value;
    *first = 0;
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
            if (!*first)
                *first = id;
        }
    return all;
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
    u32 top, all = challenges(p, &top);
    if (!all)
        return finish(p, 4317); // ERROR_INVALID_OPERATION
    *supported = all;
    *first = top;
    *target = p->status == 407;
    return finish(p, 0);
}
static u32 authorize(Http *p, const char *a, const char *b) {
    static const char digits[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    static const char prefix[] = "Authorization: Basic ";
    size_t m = length(a), n = m + 1 + length(b), out = sizeof prefix - 1;
    char *line = malloc(sizeof prefix + (n + 2) / 3 * 4 + 3);
    if (!line)
        return 8;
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
    return 0;
}
int WIN(WinHttpSetCredentials, 24)
    WinHttpSetCredentials(Handle h, u32 target, u32 scheme, const u16 *user, const u16 *password, void *params) {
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
    u32 e = a && b ? authorize(p, a, b) : 87;
    free(a);
    free(b);
    return finish(p, e);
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
