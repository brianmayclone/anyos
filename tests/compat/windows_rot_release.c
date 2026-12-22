// SPDX-License-Identifier: MIT
/* Linux x86-64 host regression for the PE64 ROT server. From the repo root:
   cc -Os -fshort-wchar -ffunction-sections -fdata-sections -Wl,--gc-sections \
      -D__stdcall= tests/compat/windows_rot_release.c libs/libwxecore/win32/automation.c -o rot-test */
#undef NDEBUG
#include <assert.h>
#include <string.h>
#define _WIN64 1
#define _M_X64 1
#define __declspec(x)
#include "../../libs/libwxecore/com.c"

static const Guid iid = {{0x12, 0x34}};
static unsigned refs, queries, replies, closes;
static int abort_reply;

static u32 add(Object *o) {
    assert(!busy && o && refs);
    return ++refs;
}
static u32 release(Object *o) {
    assert(!busy && o && refs);
    return --refs;
}
static u32 query(Object *o, const Guid *id, void **out) {
    assert(equal_id(id, &iid));
    ++queries;
    add(o);
    *out = o;
    return 0;
}

int wxe_automation_read(const void *id, int server, void *target, unsigned capacity) {
    // One method at slot 7, no arguments. Use the actual signature decoder.
    static const u8 blob[64] = {'W','X','A',1,0x12,0x34,[20]=8,1,[28]=7,1};
    assert(server && equal_id(id, &iid) && capacity >= sizeof blob);
    memcpy(target, blob, sizeof blob);
    return sizeof blob;
}

u32 WxeActivation(u32 op, uintptr_t arg, u32 ticket) {
    assert(!busy);
    if (op == 5) {
        assert(arg == 42 && ticket == 0);
        ++closes;
        return 0;
    }
    assert(ticket == 42);
    if (op == 14) {
        if (replies) return 0x80010108; // client released a successful bind
        LocalQuery *req = (LocalQuery *)arg;
        assert(req->size == sizeof(*req) - 4);
        req->operation = LOCAL_QUERY;
        req->iid = iid;
        return 0;
    }
    assert(op == 15 && !replies);
    const LocalResult *reply = (const LocalResult *)arg;
    assert(!reply->status && leases[0].automation && refs == 2);
    ++replies;
    return abort_reply ? 0x80010108 : 0;
}

static void check(int disconnect_during_reply) {
    static const Vtable vt = {query, add, release, NULL};
    Object obj = {&vt};
    abort_reply = disconnect_during_reply;
    queries = replies = closes = 0;
    refs = rot_count = 1;
    leases[0] = (RotLease){42, 1, 2, &obj, NULL};
    assert(rot_release_clients(1, 2));
    if (!abort_reply) {
        assert(!closes && refs == 2 && rot_count == 1 && leases[0].automation);
        assert(rot_release_clients(1, 2));
    }
    assert(!refs && !rot_count && !leases[0].ticket && !leases[0].automation);
    assert(!rot_release_clients(1, 2));
    assert(queries == 1 && replies == 1 && closes == 1);
}

int main(void) {
    check(0);
    check(1);
    return 0;
}
