// SPDX-License-Identifier: MIT
// Jobs for direct WXE children. A name leads to the same job again. The children lock protects
// membership and keeps process exit observation serialized with CloseHandle.
// A job holds a child slot even after both public handles have been closed.
enum { JOB_COUNT = 32, JOB_REF = 8, LIMIT_ACTIVE = 8, LIMIT_MEMORY = 0x100, LIMIT_DIE = 0x400,
       LIMIT_BREAKAWAY_OK = 0x800, LIMIT_SILENT = 0x1000, KILL_ON_CLOSE = 0x2000 };
typedef struct {
    uintptr_t handle, port, key;
    u32 flags, active;
    u32 most, ui;      // active process limit, JOB_OBJECT_UILIMIT bits
    uint64_t memory;   // committed bytes of each process
    u32 refs;          // open handles, which all have the same value
    u32 id;            // of the kernel, which also counts descendants
    int empty;         // the last direct member has left, not yet reported
    uintptr_t self;    // this process, if it is a member
} Job;
// The kernel holds the limits of a member, see kernel/src/task/restriction.rs.
#ifndef _M_IX86
DISPATCH_IMPORT uint64_t WxeRestrict(u32, uintptr_t, uint64_t);
DISPATCH_IMPORT int WxeTerminateChild(uintptr_t, u32);
#endif
// JOBOBJECT_BASIC_LIMIT_INFORMATION and the extended one, in 32-bit words
enum { WIDE = sizeof(void *) == 8, BASIC_BYTES = WIDE ? 64 : 48, EXTENDED_BYTES = WIDE ? 144 : 112,
       FLAGS_AT = 4, MOST_AT = WIDE ? 10 : 7, MEMORY_AT = WIDE ? 28 : 24 };
static Job jobs[JOB_COUNT];
static u32 job_sequence;
enum { JOIN_LIMITS = 6, LIMIT_COMMIT = 7, JOB_NEW = 9, JOB_JOIN, JOB_MOST, JOB_ACTIVE, JOB_END, JOB_CLOSE, JOB_RELEASE = 16, JOB_NAMED, JOB_END_OTHERS = 21 };

int __stdcall PostQueuedCompletionStatus(uintptr_t, u32, uintptr_t, uintptr_t);

static Job *job_lookup(uintptr_t handle) {
    Job *j = jobs + handle % JOB_COUNT;
    return handle && j->handle == handle ? j : NULL;
}

static int job_failure(u32 error) {
    leave();
    SetLastError(error);
    return 0;
}

static int enforce(const Job *j, uintptr_t process) {
    return (!j->ui || WxeRestrict(JOIN_LIMITS, process, j->ui)) &&
           (!(j->flags & LIMIT_MEMORY) || WxeRestrict(LIMIT_COMMIT, process, j->memory));
}
static int enforce_all(const Job *j) {
    if (j->self && !enforce(j, j->self)) return 0;
    for (unsigned i = 0; i < COUNT; ++i)
        if (children[i].job == j->handle && !ended(children + i) && !enforce(j, children[i].own)) return 0;
    return 1;
}

// Called with the lock held, which it releases. Another handle to a job that
// this process has open, or 0.
static uintptr_t job_again(u32 id) {
    for (unsigned i = 0; i < JOB_COUNT; ++i) {
        if (!jobs[i].handle || jobs[i].id != id) continue;
        ++jobs[i].refs;
        uintptr_t handle = jobs[i].handle;
        leave();
        return handle;
    }
    return (uintptr_t)job_failure(6);
}

uintptr_t WIN(OpenJobObjectW, 12) OpenJobObjectW(u32 access, int inherit, const u16 *name) {
    (void)access;
    if (!name || inherit) {
        SetLastError(name ? 50 : 87);
        return 0;
    }
    enter();
    uint64_t found = WxeRestrict(JOB_NAMED, 0, (uintptr_t)name);
    return found ? job_again((u32)found) : (uintptr_t)job_failure(GetLastError());
}

uintptr_t WIN(CreateJobObjectW, 8) CreateJobObjectW(const void *attrs, const u16 *name) {
    // Handles of jobs are not inherited and there is no access control on them.
    const struct { u32 size; const void *security; int inherit; } *a = attrs;
    if (a && (a->security || a->inherit)) {
        SetLastError(50);
        return 0;
    }
    enter();
    for (unsigned i = 0; i < JOB_COUNT; ++i) {
        uintptr_t h = DISPATCH_JOB | (job_sequence++ & DISPATCH_ID_MASK);
        Job *j = jobs + h % JOB_COUNT;
        if (!j->handle) {
            uint64_t made = name && *name ? WxeRestrict(JOB_NAMED, 1, (uintptr_t)name) : WxeRestrict(JOB_NEW, 0, 0);
            if (!made) return job_failure(GetLastError());
            if (made >> 32 & 1) {
                h = job_again((u32)made);
                if (h) SetLastError(183); // ERROR_ALREADY_EXISTS
                return h;
            }
            *j = (Job){.handle = h, .refs = 1, .id = (u32)made};
            leave();
            SetLastError(0);
            return h;
        }
    }
    return job_failure(4);
}

int WIN(QueryInformationJobObject, 20)
QueryInformationJobObject(uintptr_t handle, u32 cls, void *out, u32 size, u32 *written) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(handle ? 6 : 5); // Zero asks for the job of this process.
    // Class 4 is JOBOBJECT_BASIC_UI_RESTRICTIONS.
    u32 need = cls == 2 ? BASIC_BYTES : cls == 9 ? EXTENDED_BYTES : cls == 4 ? 4 : 0;
    if (!need) return job_failure(50);
    if (!out || size < need) return job_failure(24);
    Job job = *j;
    leave();
    u32 *fields = out;
    for (unsigned i = 0; i < need / 4; ++i) fields[i] = 0;
    if (cls == 4) {
        fields[0] = job.ui;
    } else {
        fields[FLAGS_AT] = cls == 9 ? job.flags : job.flags & ~(u32)LIMIT_MEMORY;
        fields[MOST_AT] = job.most;
        if (cls == 9) *(uintptr_t *)(fields + MEMORY_AT) = (uintptr_t)job.memory;
    }
    if (written) *written = need;
    return 1;
}

int WIN(SetInformationJobObject, 16)
SetInformationJobObject(uintptr_t handle, u32 cls, const void *input, u32 size) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    if (cls == 7) { // JobObjectAssociateCompletionPortInformation
        if (!input || size != 2 * sizeof(uintptr_t)) return job_failure(24);
        const uintptr_t *bind = input;
        if (j->port) return job_failure(87);
        if (!valid_job_port(bind[1])) return job_failure(6);
        j->key = bind[0];
        j->port = bind[1];
        for (unsigned i = 0; i < COUNT; ++i)
            if (children[i].job == handle)
                PostQueuedCompletionStatus(j->port, 6, j->key, children[i].tid);
    } else if (cls == 2 || cls == 9) {
        if (!input || size != (cls == 2 ? BASIC_BYTES : EXTENDED_BYTES)) return job_failure(24);
        const u32 *fields = input;
        u32 flags = fields[FLAGS_AT];
        // LIMIT_DIE asks for no error dialog after a crash. WXE never shows one.
        u32 known = LIMIT_ACTIVE | LIMIT_DIE | LIMIT_BREAKAWAY_OK | LIMIT_SILENT | KILL_ON_CLOSE | (cls == 9 ? LIMIT_MEMORY : 0);
        if (flags & ~known) return job_failure(50);
        Job next = *j;
        next.flags = flags;
        next.most = flags & LIMIT_ACTIVE ? fields[MOST_AT] : 0;
        next.memory = flags & LIMIT_MEMORY ? *(const uintptr_t *)(fields + MEMORY_AT) : 0;
        if (flags & LIMIT_MEMORY && !next.memory) return job_failure(87);
        // The kernel never loosens the limits of a running process.
        if (j->active && ((j->flags & ~flags & LIMIT_MEMORY) ||
                          (j->flags & LIMIT_MEMORY && next.memory > j->memory)))
            return job_failure(50);
        // An older kernel or a sandbox without process control cannot
        // enforce this policy. Never arm it based on a nonzero NTSTATUS.
        if ((flags & KILL_ON_CLOSE) && WxeTerminateChild(0, 0) != 2) return job_failure(50);
        if (((j->flags ^ flags) & LIMIT_SILENT) && !WxeRestrict(JOB_RELEASE, j->id, (flags & LIMIT_SILENT) != 0))
            return job_failure(GetLastError());
        if (!WxeRestrict(JOB_MOST, j->id, flags & LIMIT_ACTIVE ? next.most : ~0u) || !enforce_all(&next)) return job_failure(GetLastError());
        *j = next;
    } else if (cls == 4) { // JobObjectBasicUIRestrictions
        if (!input || size != 4) return job_failure(24);
        Job next = *j;
        next.ui = *(const u32 *)input;
        if (next.ui & ~0xffu) return job_failure(87);
        if (j->active && (j->ui & ~next.ui)) return job_failure(50);
        if (!enforce_all(&next)) return job_failure(GetLastError());
        *j = next;
    } else {
        return job_failure(50);
    }
    leave();
    return 1;
}

DISPATCH_IMPORT u32 __stdcall NtTerminateProcess(uintptr_t, u32);
// The record of a process. One whose thread handle is closed gets a new one.
static Child *member_record(uintptr_t process) {
    u32 pid = WxeNativeProcessId(process);
    if (!pid) return NULL;
    Child *free = NULL;
    for (unsigned i = 0; i < COUNT; ++i) {
        Child *c = children + i;
        if (c->open && c->open != 4 && c->tid == pid && !ended(c)) return c;
        if (!c->open && !free) free = c;
    }
    if (!free) {
        SetLastError(4);
        return NULL;
    }
    uintptr_t own = OpenProcess(0x1fffff, 0, pid);
    if (!own && !WxeNativeDuplicate(UINTPTR_MAX, process, UINTPTR_MAX, &own, 0, 0, 2)) return NULL;
    if (free->own) dispatch_close(free->own);
    *free = (Child){.tid = pid, .own = own};
    return free;
}

// Called with the lock held, which it releases. Node.js joins a job itself, so
// that its children end with it. See release_children for the end.
static int join_self(Job *j) {
    if (j->self) return job_failure(5);
    const u32 pid = GetCurrentProcessId();
    uintptr_t own = OpenProcess(0x1fffff, 0, pid);
    if (!own) return job_failure(GetLastError());
    if (!enforce(j, own) || !WxeRestrict(JOB_JOIN, own, j->id)) {
        u32 error = GetLastError();
        dispatch_close(own);
        return job_failure(error);
    }
    j->self = own;
    ++j->active;
    j->empty = 0;
    if (j->port) PostQueuedCompletionStatus(j->port, 6, j->key, pid);
    leave();
    return 1;
}

int WIN(AssignProcessToJobObject, 8)
AssignProcessToJobObject(uintptr_t handle, uintptr_t process) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    if (WxeNativeProcessId(process) == GetCurrentProcessId()) return join_self(j);
    Child *child = member_record(process);
    if (!child) return job_failure(GetLastError());
    if (child->job || ended(child)) return job_failure(5);
    if (!enforce(j, child->own)) return job_failure(GetLastError());
    if (!WxeRestrict(JOB_JOIN, child->own, j->id)) {
        u32 error = GetLastError();
        // Windows ends a process that would exceed the limit.
        if (error == 1816) NtTerminateProcess(child->own, error);
        return job_failure(error);
    }
    child->job = handle;
    child->open |= JOB_REF;
    ++j->active;
    j->empty = 0;
    if (j->port) PostQueuedCompletionStatus(j->port, 6, j->key, child->tid);
    leave();
    return 1;
}

// Do not hold the completion queue lock while observing child exit.
void poll_jobs(uintptr_t port) {
    enter();
    for (unsigned i = 0; i < COUNT; ++i) {
        Child *c = children + i;
        if (!c->job) continue;
        Job *j = job_lookup(c->job);
        if (!j || (port && j->port != port)) continue;
        if (!ended(c)) continue;
        c->job = 0;
        c->open &= ~JOB_REF;
        --j->active;
        if (j->port) PostQueuedCompletionStatus(j->port, 7, j->key, c->tid);
        j->empty = !j->active;
    }
    // Processes that members started may still run.
    for (unsigned i = 0; i < JOB_COUNT; ++i) {
        Job *j = jobs + i;
        if (!j->empty || !j->port || (port && j->port != port) || (u32)WxeRestrict(JOB_ACTIVE, j->id, 0)) continue;
        j->empty = 0;
        PostQueuedCompletionStatus(j->port, 4, j->key, 0);
    }
    leave();
}

// Also ends the processes that members have started.
static int terminate_members(const Job *j, u32 code) {
    return WxeRestrict(JOB_END, j->id, code) != 0;
}

int WIN(TerminateJobObject, 8) TerminateJobObject(uintptr_t handle, u32 code) {
    enter();
    const Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    if (!terminate_members(j, code)) return job_failure(5);
    leave();
    poll_jobs(0);
    return 1;
}

int close_job(uintptr_t handle) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    if (j->refs > 1) {
        --j->refs;
        leave();
        return 1;
    }
    if ((j->flags & KILL_ON_CLOSE) && !terminate_members(j, 0)) return job_failure(5);
    for (unsigned i = 0; i < COUNT; ++i) {
        Child *c = children + i;
        if (c->job != handle) continue;
        c->job = 0;
        c->open &= ~JOB_REF;
        if (!c->open && !c->done) WxePollChild(c->tid, NULL, 1);
    }
    if (j->self) dispatch_close(j->self);
    WxeRestrict(JOB_CLOSE, j->id, 0);
    *j = (Job){0};
    leave();
    return 1;
}
