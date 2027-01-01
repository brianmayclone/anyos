// SPDX-License-Identifier: MIT
// Own-process WXE service dispatch. Control callbacks and ServiceMain run
// inside the launched PE. No callback pointer crosses the kernel boundary.
#pragma once

typedef u32 (__stdcall *ServiceThread)(void *);
typedef void (__stdcall *ServiceMain)(u32, u16 **);
typedef void (__stdcall *ServiceMainA)(u32, char **);
typedef void (__stdcall *ServiceHandler)(u32);
typedef u32 (__stdcall *ServiceHandlerEx)(u32, u32, void *, void *);
DISPATCH_IMPORT Handle __stdcall CreateThread(const u32 *, uintptr_t, ServiceThread, void *, u32, u32 *);
DISPATCH_IMPORT u32 __stdcall ExpandEnvironmentStringsW(const u16 *, u16 *, u32);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
extern int wxe_split_executable(const void *, int, u16 [512], const void **);

enum { ARGUMENTS = 32, ARG_UNITS = (8192 - 4) / 2, STATUS_HANDLE = 0x5e000001 };
typedef struct {
    u32 count;
    u16 data[ARG_UNITS];
} ServiceArgs;
typedef struct {
    uint64_t image, tail;
    ServiceArgs args;
} StartPacket;
_Static_assert(offsetof(StartPacket, args) == 16 && sizeof(ServiceArgs) == 8192, "WXE service packet");

static u32 start_service(const u16 *name, u32 count, const u16 **args, u32 depth);
// Start what a service needs and wait until it runs. RPC and the launching of
// COM servers are part of the runtime and always there.
static u32 start_needed(const u16 *list, u32 depth) {
    for (; list && *list; list += length(list, MAX_NAME + 1) + 1) {
        if (equal(list, L"RpcSs") || equal(list, L"DcomLaunch") || equal(list, L"RpcEptMapper")) continue;
        if (depth == 8) return 1059; // ERROR_CIRCULAR_DEPENDENCY
        u32 live[9];
        if (WxeService(SC_QUERY, (Handle)list, (Handle)live, 0) || live[1] == 1) {
            u32 err = start_service(list, 0, NULL, depth + 1);
            if (err == NO_SERVICE) return 1075; // ERROR_SERVICE_DEPENDENCY_DELETED
            if (err == 1059) return err;
            if (err && err != 1056) return 1068; // ERROR_SERVICE_DEPENDENCY_FAIL
        }
        for (u32 waited = 0;; waited += 20) {
            if (WxeService(SC_QUERY, (Handle)list, (Handle)live, 0) || live[1] == 1 || waited == 30000) return 1068;
            if (live[1] == 4) break;
            Sleep(20);
        }
    }
    return 0;
}

static u32 pack_arguments(ServiceArgs *to, const u16 *name, u32 count, const u16 **args, u32 *units) {
    to->count = count + 1;
    u32 used = 0;
    for (u32 i = 0; i <= count; ++i) {
        const u16 *arg = i ? args[i - 1] : name;
        if (!arg) return INVALID;
        u32 chars = length(arg, ARG_UNITS - used);
        if (chars >= ARG_UNITS - used) return 206;
        __builtin_memcpy(to->data + used, arg, 2 * (chars + 1));
        used += chars + 1;
    }
    *units = used;
    return 0;
}

static u32 launch_service(const u16 *name, const Config *cfg, u32 count, const u16 **args, u32 depth) {
    if (cfg->start == 4)
        return 1058;
    if (driver(cfg->type))
        return 1275; // ERROR_DRIVER_BLOCKED: anyOS never loads one
    if (cfg->type != 16 || (cfg->start != 2 && cfg->start != 3))
        return UNSUPPORTED;
    if (cfg->account && *cfg->account && !equal(cfg->account, L"LocalSystem"))
        return 1057;
    if (!cfg->binary || !*cfg->binary)
        return BAD_DATA;
    u32 needed = start_needed(cfg->dependencies, depth);
    if (needed) return needed;
    Handle heap = GetProcessHeap();
    StartPacket *packet = HeapAlloc(heap, 8, sizeof(StartPacket) + MAX_CONFIG);
    if (!packet)
        return 8;
    u16 *line = (u16 *)(packet + 1), image[512];
    const void *tail;
    u32 err = 0;
    u32 n = ExpandEnvironmentStringsW(cfg->binary, line, MAX_CONFIG / 2);
    if (!n || n > MAX_CONFIG / 2)
        err = 206;
    else if (!wxe_split_executable(line, 1, image, &tail))
        err = GetLastError();
    else if (!*image)
        err = BAD_DATA;
    else {
        packet->image = (Handle)image;
        packet->tail = (Handle)tail;
        u32 used;
        err = pack_arguments(&packet->args, name, count, args, &used);
        if (!err)
            err = WxeService(SC_START, (Handle)name, (Handle)packet, 4 + 2 * used);
    }
    HeapFree(heap, 0, packet);
    return err;
}

static u32 start_service(const u16 *name, u32 count, const u16 **args, u32 depth) {
    Handle key;
    if (!service_key(name, &key))
        return GetLastError();
    Handle heap = GetProcessHeap();
    Config *cfg = HeapAlloc(heap, 8, MAX_CONFIG);
    u32 need;
    int ok = cfg && read_config(key, cfg, cfg, MAX_CONFIG, &need);
    u32 err = !cfg ? 8 : !ok ? GetLastError() : marked(key) ? MARKED : 0;
    RegCloseKey(key);
    if (!err)
        err = launch_service(name, cfg, count, args, depth);
    if (cfg)
        HeapFree(heap, 0, cfg);
    return err;
}
// An ordinary account only names the service. The kernel takes everything else
// from the registry and checks the list of the service.
static u32 request_service(const u16 *name, u32 count, const u16 **args) {
    Handle heap = GetProcessHeap();
    StartPacket *packet = HeapAlloc(heap, 8, sizeof(StartPacket));
    if (!packet) return 8;
    u32 used, err = pack_arguments(&packet->args, name, count, args, &used);
    if (!err) err = WxeService(SC_REQUEST, (Handle)name, (Handle)packet, 4 + 2 * used);
    HeapFree(heap, 0, packet);
    return err;
}
int WIN(StartServiceW, 12) StartServiceW(Handle h, u32 count, const u16 **args) {
    u16 name[MAX_NAME + 1];
    if (!lookup(h, SERVICE, 0x10, name))
        return 0;
    if (count > ARGUMENTS || (count && !args))
        return fail(INVALID);
    u32 identity;
    if (!principal(&identity)) return fail(DENIED);
    u32 err = administrator(identity) ? start_service(name, count, args, 0) : request_service(name, count, args);
    return err ? fail(err) : 1;
}

int WIN(ControlService, 12) ControlService(Handle h, u32 control, u32 *out) {
    u16 name[MAX_NAME + 1];
    if (!out)
        return fail(INVALID);
    if (control != 1 && control != 4)
        return fail(1052);
    if (!lookup(h, SERVICE, control == 1 ? 0x20 : 0x80, name))
        return 0;
    u32 err = WxeService(SC_CONTROL, (Handle)name, control, (Handle)out);
    return err ? fail(err) : 1;
}

typedef struct {
    const u16 *name;
    ServiceMain main;
} TableEntry;
typedef struct {
    const char *name;
    ServiceMainA main;
} TableEntryA;
typedef struct {
    ServiceArgs args;
    ServiceMain main;
    ServiceMainA ansi;
    union {
        u16 *wide[ARGUMENTS + 2];
        char *narrow[ARGUMENTS + 2];
    } argv;
} ServiceWork;
static struct {
    int active;
    ServiceHandler basic;
    ServiceHandlerEx extended;
    void *context;
    u32 accepted; // dwControlsAccepted of the last status
    u32 state;    // dwCurrentState of the last status, 0 before the first
} dispatcher;
extern u32 wxe_desktop_session(void);

// An own-process service is identified by its launch, not its table name.
static Handle register_handler(const void *name, ServiceHandler basic, ServiceHandlerEx extended, void *ctx) {
    if (!name || (!basic && !extended))
        return fail(INVALID);
    enter();
    int active = dispatcher.active;
    if (active) {
        dispatcher.basic = basic;
        dispatcher.extended = extended;
        dispatcher.context = ctx;
    }
    leave();
    return active ? STATUS_HANDLE : fail(1063);
}
Handle WIN(RegisterServiceCtrlHandlerExW, 12)
RegisterServiceCtrlHandlerExW(const u16 *name, ServiceHandlerEx handler, void *context) {
    return register_handler(name, NULL, handler, context);
}
Handle WIN(RegisterServiceCtrlHandlerW, 8)
RegisterServiceCtrlHandlerW(const u16 *name, ServiceHandler handler) {
    return register_handler(name, handler, NULL, NULL);
}
Handle WIN(RegisterServiceCtrlHandlerExA, 12)
RegisterServiceCtrlHandlerExA(const char *name, ServiceHandlerEx handler, void *context) {
    return register_handler(name, NULL, handler, context);
}
Handle WIN(RegisterServiceCtrlHandlerA, 8)
RegisterServiceCtrlHandlerA(const char *name, ServiceHandler handler) {
    return register_handler(name, handler, NULL, NULL);
}
int WIN(SetServiceStatus, 8) SetServiceStatus(Handle handle, const u32 *status) {
    enter();
    int valid = handle == STATUS_HANDLE && dispatcher.active && (dispatcher.basic || dispatcher.extended);
    leave();
    if (!valid)
        return fail(BAD_HANDLE);
    if (!status)
        return fail(INVALID);
    u32 err = WxeService(SC_STATUS, (Handle)status, 0, 0);
    if (!err) {
        __atomic_store_n(&dispatcher.accepted, status[2], __ATOMIC_RELEASE);
        __atomic_store_n(&dispatcher.state, status[1], __ATOMIC_RELEASE);
    }
    return err ? fail(err) : 1;
}
static u32 __stdcall service_worker(void *arg) {
    ServiceWork *work = arg;
    if (work->ansi)
        work->ansi(work->args.count, work->argv.narrow);
    else
        work->main(work->args.count, work->argv.wide);
    HeapFree(GetProcessHeap(), 0, work);
    return 0;
}

// SERVICE_CONTROL_SESSIONCHANGE with WTS_SESSION_LOGOFF or WTS_SESSION_LOGON.
static void session_event(u32 event, u32 id) {
    enter();
    ServiceHandlerEx extended = dispatcher.extended;
    void *ctx = dispatcher.context;
    leave();
    u32 notification[2] = {sizeof notification, id};
    if (extended && id)
        extended(14, event, notification, ctx);
}
// A logon before the service accepts the event stays pending. The service
// may have listed the sessions shortly before the user appeared.
static void watch_session(u32 *seen, u32 *tick) {
    if (!(__atomic_load_n(&dispatcher.accepted, __ATOMIC_ACQUIRE) & 0x80) || ++*tick % 25)
        return;
    u32 now = wxe_desktop_session(), old = *seen;
    if (now == old)
        return;
    *seen = now;
    session_event(6, old);
    session_event(5, now);
}

static u32 serve_controls(Handle thread, u32 seen) {
    u32 err = WxeService(SC_READY, 0, 0, 0), tick = 0;
    while (!err) {
        u32 code;
        err = WxeService(SC_POLL, (Handle)&code, 0, 0);
        if (err == NO_ACTIVE_SERVICE)
            return 0;
        if (err == 997) {
            u32 result = 258;
            if (thread) result = dispatch_wait(thread, 10);
            else Sleep(10);
            if (result == 258) {
                watch_session(&seen, &tick);
                err = 0;
                continue;
            }
            if (result)
                return GetLastError();
            // The thread returned. It may have just published STOPPED.
            err = WxeService(SC_POLL, (Handle)&code, 0, 0);
            if (err == NO_ACTIVE_SERVICE)
                return 0;
            // A service runs on without this thread until it reports its end.
            // Those of .NET return from ServiceMain once they have started.
            if (err == 997) {
                if (!__atomic_load_n(&dispatcher.state, __ATOMIC_ACQUIRE)) return 1067;
                thread = 0;
                err = 0;
                continue;
            }
        }
        if (err)
            return err;
        enter();
        ServiceHandler basic = dispatcher.basic;
        ServiceHandlerEx extended = dispatcher.extended;
        void *ctx = dispatcher.context;
        leave();
        // User code may call SetServiceStatus; hold no service table lock.
        u32 reply = 0;
        if (extended)
            reply = extended(code, 0, NULL, ctx);
        else if (basic)
            basic(code);
        else
            reply = 1052;
        err = WxeService(SC_REPLY, reply, 0, 0);
    }
    return err;
}

// The PE32 ACP may be UTF-8. Each UTF-16 unit needs at most three bytes,
// including the terminators. Keep all argv storage alive through ServiceMain.
enum { ANSI_BYTES = ARG_UNITS * 3 };
static u32 prepare_service_args(ServiceWork *work) {
    if (!work->args.count || work->args.count > ARGUMENTS + 1)
        return BAD_DATA;
    u32 used = 0, bytes = 0;
    for (u32 i = 0; i < work->args.count; ++i) {
        u16 *arg = work->args.data + used;
        u32 n = length(arg, ARG_UNITS - used);
        if (n >= ARG_UNITS - used || (!i && !n))
            return BAD_DATA;
        used += n + 1;
        if (work->ansi) {
            char *dest = (char *)(work + 1) + bytes;
            int written = WideCharToMultiByte(0, 0, arg, n + 1, dest, ANSI_BYTES - bytes, NULL, NULL);
            if (written <= 0) {
                u32 err = GetLastError();
                return err ? err : BAD_DATA;
            }
            work->argv.narrow[i] = dest;
            bytes += (u32)written;
        } else {
            work->argv.wide[i] = arg;
        }
    }
    return 0;
}

static int dispatch_service(ServiceMain main, ServiceMainA ansi) {
    Handle heap = GetProcessHeap();
    ServiceWork *work = HeapAlloc(heap, 8, sizeof(ServiceWork) + (ansi ? ANSI_BYTES : 0));
    if (!work)
        return fail(8);
    u32 err = 997;
    for (unsigned attempt = 0; attempt < 1000 && err == 997; ++attempt) {
        err = WxeService(SC_CONNECT, (Handle)&work->args, 0, 0);
        if (err == 997)
            Sleep(1);
    }
    work->main = main;
    work->ansi = ansi;
    if (!err)
        err = prepare_service_args(work);
    if (err) {
        HeapFree(heap, 0, work);
        return fail(err == 997 ? 1063 : err);
    }
    enter();
    dispatcher.active = 1;
    dispatcher.accepted = 0;
    dispatcher.state = 0;
    leave();
    // The worker frees the arguments.
    u16 name[MAX_NAME + 1];
    u32 units = length(work->args.data, MAX_NAME);
    __builtin_memcpy(name, work->args.data, 2 * units);
    name[units] = 0;
    u32 session = wxe_desktop_session();
    Handle thread = CreateThread(NULL, 0, service_worker, work, 0, NULL);
    if (!thread) {
        err = GetLastError();
        HeapFree(heap, 0, work);
    } else {
        err = serve_controls(thread, session);
        dispatch_close(thread);
        Handle held = hold_entries();
        if (held) {
            finish_removal(name);
            release_entries(held);
        }
    }
    enter();
    dispatcher.active = 0;
    dispatcher.basic = NULL;
    dispatcher.extended = NULL;
    dispatcher.context = NULL;
    leave();
    return err ? fail(err) : 1;
}

int WIN(StartServiceCtrlDispatcherW, 4) StartServiceCtrlDispatcherW(const TableEntry *table) {
    if (!table || !table->name || !table->main)
        return fail(INVALID);
    if (table[1].name || table[1].main)
        return fail(UNSUPPORTED);
    return dispatch_service(table->main, NULL);
}
int WIN(StartServiceCtrlDispatcherA, 4) StartServiceCtrlDispatcherA(const TableEntryA *table) {
    if (!table || !table->name || !table->main)
        return fail(INVALID);
    if (table[1].name || table[1].main)
        return fail(UNSUPPORTED);
    return dispatch_service(NULL, table->main);
}
