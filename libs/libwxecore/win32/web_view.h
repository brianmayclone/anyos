// SPDX-License-Identifier: MIT
// Real pages for the WebBrowser control. The installed WebView2 runtime shows
// them in a child window of the control; its events become those of the control.
// Without a runtime the control keeps to blank pages.
#pragma once
#ifdef _M_IX86
#define WEB_CPU L"x86"
#else
#define WEB_CPU L"x64"
#endif
DISPATCH_IMPORT uintptr_t LoadLibraryExW(const u16 *, uintptr_t, u32);
DISPATCH_IMPORT void *GetProcAddress(uintptr_t, const char *);
DISPATCH_IMPORT u32 ExpandEnvironmentStringsW(const u16 *, u16 *, u32);
long RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
long RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
long RegCloseKey(uintptr_t);
void *SHCreateMemStream(const u8 *, u32);

enum { ON_ENVIRONMENT, ON_CONTROLLER, ON_STARTING, ON_COMPLETED, ON_TITLE, ON_WINDOW, HANDLERS };
static const u32 handler_ids[HANDLERS][4] = {{0x4e8a3389, 0x4bd2c9d8, 0x4f12b5b6, 0x4dc16cee},
                                             {0x6c4819f3, 0x4260c9b7, 0xf5c92781, 0x8cf6e7bd},
                                             {0x9adbe429, 0x432bf36d, 0x88f8dc9d, 0xe376bd1f},
                                             {0xd33a35bf, 0x4f981c49, 0x6e00ab93, 0x1cfe3305},
                                             {0xf5f2b923, 0x4042953e, 0xa1f3959f, 0xd4afe118},
                                             {0xd4c185fe, 0x4989c81c, 0x3f2daf97, 0x5156aba7}},
                 id_view_2[4] = {0x9e8f0cf8, 0x4b5ee670, 0xe073bcb2, 0x4c18e361},
                 id_environment_2[4] = {0x41f3632b, 0x404f5ef4, 0x602d82ad, 0x219a5a6c},
                 id_completed_2[4] = {0xfdf8b738, 0x4db2ee1e, 0x7d8d29a3, 0x92d7747b};
// The runtime owns the handlers for as long as it needs them, so they live
// apart from the control and only know it while it exists.
struct WebView {
    const void *const *handler[HANDLERS];
    int references, starting, expected, inside, cancelled;
    struct Browser *owner;
    void *environment, *controller, *view;
    u16 *url, *headers;
    void *post;
    uint64_t navigation;
};
typedef struct WebView WebView;

// ---- the runtime ----
static int read_folder(uintptr_t root, const u16 *path, const u16 *name, u32 access, u16 *out, u32 units) {
    uintptr_t key;
    u32 type = 0, bytes = (units - 1) * 2;
    if (RegOpenKeyExW(root, path, 0, 0x20019 | access, &key)) return 0;
    long error = RegQueryValueExW(key, name, NULL, &type, out, &bytes);
    RegCloseKey(key);
    if (error || type != 1 || bytes < 4 || bytes % 2 || bytes / 2 >= units || !out[0]) return 0;
    out[bytes / 2] = 0;
    return 1;
}
typedef u32 (*CreateEnvironment)(int, int, const u16 *, void *, void *);
static CreateEnvironment runtime_entry(int *kind) {
    static const u16 policy[] = L"Software\\Policies\\Microsoft\\Edge\\WebView2\\BrowserExecutableFolder",
                     client[] = L"Software\\Microsoft\\EdgeUpdate\\ClientState\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
                     tail[] = L"\\EBWebView\\" WEB_CPU L"\\EmbeddedBrowserWebView.dll";
    static CreateEnvironment entry;
    static int found;
    CreateEnvironment known = __atomic_load_n(&entry, __ATOMIC_ACQUIRE);
    if (known) return *kind = found, known;
    static const uintptr_t roots[2] = {0x80000002u, 0x80000001u};
    u16 path[320];
    int from = -1; // 1: a folder chosen by policy, 0: the installed runtime
    for (int i = 0; i < 2 && from < 0; ++i)
        if (read_folder(roots[i], policy, L"*", 0, path, 260)) from = 1;
    for (int i = 0; i < 2 && from < 0; ++i)
        if (read_folder(roots[i], client, L"EBWebView", 0x200, path, 260)) from = 0;
    if (from < 0) {
        say("wxe browser: no WebView2 runtime folder registered\n");
        return NULL;
    }
    u32 n = length(path);
    if (path[n - 1] == '\\') --n;
    __builtin_memcpy(path + n, tail, sizeof tail);
    uintptr_t module = LoadLibraryExW(path, 0, 8); // its neighbours come from its own folder
    known = module ? (CreateEnvironment)GetProcAddress(module, "CreateWebViewEnvironmentWithOptionsInternal") : NULL;
    if (!known) {
        say(module ? "wxe browser: WebView2 environment entry missing\n"
                   : "wxe browser: WebView2 runtime DLL could not be loaded\n");
        return NULL;
    }
    *kind = found = from;
    __atomic_store_n(&entry, known, __ATOMIC_RELEASE);
    return known;
}
static int is_web(const u16 *url) { return after(url, "https:") || after(url, "http:") || after(url, "file:"); }

// ---- life ----
static void web_forget_request(WebView *v) {
    void *post = v->post;
    SysFreeString(v->url), SysFreeString(v->headers);
    v->url = v->headers = NULL, v->post = NULL;
    drop(post);
}
static u32 web_release(WebView *v) {
    int left = __atomic_sub_fetch(&v->references, 1, __ATOMIC_ACQ_REL);
    if (left) return (u32)left;
    web_forget_request(v);
    free(v);
    return 0;
}
static void web_end(WebView *v) {
    void *view = v->view, *controller = v->controller, *environment = v->environment;
    v->view = v->controller = v->environment = NULL;
    drop(view);
    if (controller) METHOD(controller, 24)(controller); // Close
    drop(controller), drop(environment);
}
static void web_enter(WebView *v) {
    __atomic_add_fetch(&v->references, 1, __ATOMIC_RELAXED);
    ++v->inside;
}
static void web_leave(WebView *v) {
    // A program may end the control during an event; the page ends after it.
    if (!--v->inside && !v->owner) web_end(v);
    web_release(v);
}
static void web_close(Browser *b) {
    WebView *v = b->web;
    b->web = NULL, b->on_web = 0;
    if (!v) return;
    v->owner = NULL;
    if (!v->inside) web_end(v);
    web_release(v);
}
static void web_layout(Browser *b) {
    WebView *v = b->web;
    if (!v || !v->controller) return;
    if (exposed(b)) METHOD(v->controller, 6, Rect)(v->controller, page_bounds(b));
    METHOD(v->controller, 4, int)(v->controller, exposed(b) && b->on_web);
}
// The page moves between the control's window and its helper window, so that it
// survives while the control is not in place.
static void web_parent(Browser *b, Hwnd parent) {
    WebView *v = b->web;
    if (v && v->controller && parent) METHOD(v->controller, 22, Hwnd)(v->controller, parent);
}
static void web_focus(Browser *b) {
    if (exposed(b) && b->on_web && b->web && b->web->controller) METHOD(b->web->controller, 12, int)(b->web->controller, 0);
}
static void web_stop(Browser *b) {
    WebView *v = b->web;
    if (!v || !b->on_web) return;
    web_forget_request(v);
    v->expected = 0;
    if (v->view && !v->inside) METHOD(v->view, 43)(v->view);
}

// ---- a request ----
static u32 web_send(WebView *v) {
    u32 hr = FAILED;
    ++v->expected; // the event may come during the call
    if (v->headers || v->post) {
        void *view = query(v->view, id_view_2), *environment = query(v->environment, id_environment_2), *request = NULL;
        if (view && environment)
            hr = METHOD(environment, 8, const u16 *, const u16 *, void *, const u16 *, void **)(
                environment, v->url, v->post ? L"POST" : L"GET", v->post, v->headers ? v->headers : L"", &request);
        if (request) hr = METHOD(view, 63, void *)(view, request);
        drop(request), drop(environment), drop(view);
    } else {
        hr = METHOD(v->view, 5, const u16 *)(v->view, v->url);
    }
    if ((int)hr < 0) {
        say("wxe browser: WebView2 request rejected\n");
        if (v->expected) --v->expected;
    }
    web_forget_request(v);
    return (int)hr < 0 ? hr : 0;
}
static void web_failed(WebView *v, u32 error) {
    Browser *b = v->owner;
    v->starting = 0;
    if (!b || !b->on_web) return;
    web_forget_request(v);
    b->on_web = 0;
    b->error = error;
    // The controller can already cover the local page when the first request fails.
    u32 generation = b->generation;
    web_layout(b);
    if (v->owner == b) arrive(b, generation);
}
static const Variant *plain(const Variant *v) {
    while (v && v->type == (VT_BYREF | VT_VARIANT)) v = v->object;
    return v;
}
static void web_handlers(WebView *);
static u32 web_navigate(Browser *b, const u16 *url, const Variant *post, const Variant *headers) {
    WebView *v = b->web;
    if (!v) {
        if (!(v = malloc(sizeof *v))) return NOMEM;
        *v = (WebView){.references = 1, .owner = b};
        web_handlers(v);
        b->web = v;
    }
    web_forget_request(v);
    if (!(v->url = SysAllocStringLen(url, length(url)))) return NOMEM;
    if ((headers = plain(headers)) && headers->type == VT_BSTR && length(headers->string))
        v->headers = SysAllocStringLen(headers->string, length(headers->string));
    if ((post = plain(post)) && (post->type & ~VT_BYREF) == (VT_ARRAY | VT_UI1)) {
        const SafeArray *bytes = post->type & VT_BYREF ? *(SafeArray *const *)post->object : post->object;
        if (bytes && bytes->dims == 1 && bytes->bounds[0].count) v->post = SHCreateMemStream(bytes->data, bytes->bounds[0].count);
    }
    if (v->view) return web_send(v);
    if (v->starting) return 0; // sent once the page exists
    int kind = 0;
    CreateEnvironment entry = runtime_entry(&kind);
    u16 data[260];
    if (!entry) return UNKNOWN_PROTOCOL;
    u32 size = ExpandEnvironmentStringsW(L"%LOCALAPPDATA%\\Microsoft\\Windows\\WebBrowser", data, 260);
    if (!size || size > 260) {
        say("wxe browser: WebView2 data folder unavailable or too long\n");
        return FAILED;
    }
    v->starting = 1;
    u32 hr = entry(1, kind, data, NULL, &v->handler[ON_ENVIRONMENT]);
    if ((int)hr < 0) {
        say("wxe browser: WebView2 environment creation rejected\n");
        v->starting = 0;
    }
    return (int)hr < 0 ? hr : 0;
}

// ---- answers and events of the runtime ----
#define VIEW(self, as) ((WebView *)((u8 *)(self) - sizeof(void *) * (as)))
static u32 on_environment(void *s, u32 hr, void *environment) {
    WebView *v = VIEW(s, ON_ENVIRONMENT);
    web_enter(v);
    if (v->owner) {
        int creating_controller = (int)hr >= 0 && environment;
        if (creating_controller) {
            retain(v->environment = environment);
            Browser *b = v->owner;
            hr = METHOD(environment, 3, Hwnd, void *)(environment, b->window ? b->window : b->helper, &v->handler[ON_CONTROLLER]);
        } else if ((int)hr >= 0) {
            hr = FAILED;
        }
        if ((int)hr < 0) {
            say(creating_controller ? "wxe browser: WebView2 controller creation rejected\n"
                                    : "wxe browser: WebView2 environment unavailable\n");
            web_failed(v, hr);
        }
    }
    web_leave(v);
    return 0;
}
static u32 on_controller(void *s, u32 hr, void *controller) {
    WebView *v = VIEW(s, ON_CONTROLLER);
    web_enter(v);
    if (!v->owner) {
        if ((int)hr >= 0 && controller) METHOD(controller, 24)(controller);
    } else {
        void *settings = NULL;
        uint64_t token;
        if ((int)hr >= 0 && controller) {
            retain(v->controller = controller);
            hr = METHOD(controller, 25, void **)(controller, &v->view);
        }
        if ((int)hr < 0 || !v->view) {
            say("wxe browser: WebView2 controller or view unavailable\n");
            web_failed(v, (int)hr < 0 ? hr : (u32)FAILED);
        } else {
            static const struct { int as, slot; } events[] = {{ON_STARTING, 7}, {ON_COMPLETED, 15}, {ON_TITLE, 46}, {ON_WINDOW, 44}};
            for (u32 i = 0; i < sizeof events / sizeof *events; ++i)
                METHOD(v->view, events[i].slot, void *, uint64_t *)(v->view, &v->handler[events[i].as], &token);
            if (!METHOD(v->view, 3, void **)(v->view, &settings) && settings) {
                METHOD(settings, 10, int)(settings, 0); // no status bar inside a program
                METHOD(settings, 12, int)(settings, 0); // no developer tools
            }
            drop(settings);
            v->starting = 0;
            // The control may have come into place while the runtime started.
            web_parent(v->owner, v->owner->window ? v->owner->window : v->owner->helper);
            web_layout(v->owner);
            if (v->url && (int)(hr = web_send(v)) < 0) web_failed(v, hr);
        }
    }
    web_leave(v);
    return 0;
}
void CoTaskMemFree(void *);
static u16 *take_text(void *object, int slot) {
    u16 *text = NULL;
    if (METHOD(object, slot, u16 **)(object, &text) || !text) return NULL;
    u16 *copy = SysAllocStringLen(text, length(text));
    CoTaskMemFree(text);
    return copy;
}
// Navigations of the program itself were announced before they were sent. All
// others come from the page: links, scripts and the redirections of a server.
static u32 on_starting(void *s, void *sender, void *args) {
    WebView *v = VIEW(s, ON_STARTING);
    (void)sender;
    int redirected = 0;
    uint64_t navigation = 0;
    METHOD(args, 5, int *)(args, &redirected);
    METHOD(args, 9, uint64_t *)(args, &navigation);
    Browser *b = v->owner;
    if (!redirected && v->expected) {
        --v->expected;
        if (b && b->on_web) accept_location(b);
        v->navigation = navigation, v->cancelled = 0;
        return 0;
    }
    u16 *url = b && b->on_web ? take_text(args, 3) : NULL;
    if (!url) return 0;
    web_enter(v);
    retain(FACE(b, AS_BROWSER));
    v->navigation = navigation;
    int16_t cancel = 0;
    announce(b, url, NULL, NULL, NULL, NULL, &cancel);
    v->cancelled = cancel || !v->owner;
    if (v->cancelled) {
        METHOD(args, 8, int)(args, 1);
    } else {
        SysFreeString(b->url);
        b->url = SysAllocStringLen(url, length(url));
        if (!redirected) remember(b, url);
        if (!b->busy) {
            b->busy = 1;
            set_state(b, LOADING);
            fire(b, 106, NULL, 0); // DownloadBegin
        }
    }
    SysFreeString(url);
    drop(FACE(b, AS_BROWSER));
    web_leave(v);
    return 0;
}
static u32 web_error(void *args) {
    static const u16 codes[] = {8, 0x19, 0x19, 0x19, 0x19, 0x19, 5, 0xb, 8, 8, 8, 0xa, 4, 5, 8, 0x14, 8, 9, 9};
    int status = 0, http = 0;
    void *more = query(args, id_completed_2);
    if (more) METHOD(more, 6, int *)(more, &http);
    drop(more);
    if (http >= 400) return (u32)http; // NavigateError gives the server's answer as it is
    METHOD(args, 4, int *)(args, &status);
    return 0x800c0000u | (status >= 0 && status < (int)(sizeof codes / sizeof *codes) ? codes[status] : 8);
}
static u32 on_completed(void *s, void *sender, void *args) {
    WebView *v = VIEW(s, ON_COMPLETED);
    Browser *b = v->owner;
    int success = 0;
    uint64_t navigation = 0;
    METHOD(args, 3, int *)(args, &success);
    METHOD(args, 5, uint64_t *)(args, &navigation);
    // An older page ends when a newer one replaces it.
    if (!b || !b->on_web || navigation != v->navigation || v->expected || !b->busy) return 0;
    web_enter(v);
    if (v->cancelled) {
        stop(b);
    } else {
        b->error = success ? 0 : web_error(args);
        forget_document(b);
        if ((b->document = document_create(b))) b->document->title = take_text(sender, 48);
        if (success) {
            u16 *url = take_text(sender, 4);
            if (url) SysFreeString(b->url), b->url = url;
            if (b->document && b->document->title) put(&b->title, b->document->title);
        }
        arrive(b, b->generation);
    }
    web_leave(v);
    return 0;
}
static u32 on_title(void *s, void *sender, void *args) {
    WebView *v = VIEW(s, ON_TITLE);
    Browser *b = v->owner;
    (void)args;
    u16 *title = b && b->on_web ? take_text(sender, 48) : NULL;
    if (!title) return 0;
    web_enter(v);
    SysFreeString(b->title);
    b->title = title;
    Variant value = text_value(title);
    fire(b, 113, &value, 1); // TitleChange
    web_leave(v);
    return 0;
}
// The program may refuse a new window or give the control that shows it.
static u32 on_window(void *s, void *sender, void *args) {
    WebView *v = VIEW(s, ON_WINDOW);
    Browser *b = v->owner;
    (void)sender;
    u16 *url = b ? take_text(args, 3) : NULL;
    if (!url) return 0;
    web_enter(v);
    retain(FACE(b, AS_BROWSER));
    int16_t cancel = 0;
    void *other = NULL;
    Variant wide[5] = {text_value(url), text_value(b->url), {.type = VT_I4},
                       {.type = VT_BYREF | VT_BOOL, .object = &cancel}, {.type = VT_BYREF | VT_DISPATCH, .object = &other}};
    fire(b, 273, wide, 5); // NewWindow3
    if (!cancel && !other) fire(b, 251, wide + 3, 2); // NewWindow2
    void *browser = cancel ? NULL : query(other, id_browser2);
    if (browser) {
        Variant none = {0};
        METHOD(browser, 11, const u16 *, const Variant *, const Variant *, const Variant *, const Variant *)(
            browser, url, &none, &none, &none, &none);
    }
    if (cancel || browser) METHOD(args, 6, int)(args, 1);
    drop(browser), drop(other);
    SysFreeString(url);
    drop(FACE(b, AS_BROWSER));
    web_leave(v);
    return 0;
}
#define HANDLER(as, method)                                                                            \
    static u32 query_##as(void *s, const void *id, void **out) {                                       \
        if (!out) return POINTER;                                                                      \
        *out = NULL;                                                                                   \
        if (!id || (!same(id, id_unknown) && !same(id, handler_ids[as]))) return NO_INTERFACE;         \
        __atomic_add_fetch(&VIEW(s, as)->references, 1, __ATOMIC_RELAXED);                             \
        *out = s;                                                                                      \
        return 0;                                                                                      \
    }                                                                                                  \
    static u32 add_##as(void *s) { return (u32)__atomic_add_fetch(&VIEW(s, as)->references, 1, __ATOMIC_RELAXED); } \
    static u32 release_##as(void *s) { return web_release(VIEW(s, as)); }                              \
    static const void *const table_##as[] = {query_##as, add_##as, release_##as, method};
HANDLER(ON_ENVIRONMENT, on_environment)
HANDLER(ON_CONTROLLER, on_controller)
HANDLER(ON_STARTING, on_starting)
HANDLER(ON_COMPLETED, on_completed)
HANDLER(ON_TITLE, on_title)
HANDLER(ON_WINDOW, on_window)
static void web_handlers(WebView *v) {
    static const void *const *const tables[HANDLERS] = {table_ON_ENVIRONMENT, table_ON_CONTROLLER, table_ON_STARTING,
                                                        table_ON_COMPLETED, table_ON_TITLE, table_ON_WINDOW};
    for (int i = 0; i < HANDLERS; ++i) v->handler[i] = tables[i];
}
