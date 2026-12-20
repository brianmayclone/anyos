// SPDX-License-Identifier: MIT
// Anonymous Win64 jobs for direct WXE children. The children lock protects
// membership and keeps process exit observation serialized with CloseHandle.
// A job holds a child slot even after both public handles have been closed.
enum { JOB_COUNT = 32, JOB_REF = 8, LIMIT_BREAKAWAY_OK = 0x800, KILL_ON_CLOSE = 0x2000 };
typedef struct {
    uintptr_t handle, port, key;
    u32 flags, active;
} Job;
static Job jobs[JOB_COUNT];
static u32 job_sequence;

DISPATCH_IMPORT int WxeTerminateChild(uintptr_t, u32);
int PostQueuedCompletionStatus(uintptr_t, u32, uintptr_t, uintptr_t);

static Job *job_lookup(uintptr_t handle) {
    Job *j = jobs + handle % JOB_COUNT;
    return handle && j->handle == handle ? j : NULL;
}

static int job_failure(u32 error) {
    leave();
    SetLastError(error);
    return 0;
}

uintptr_t WIN(CreateJobObjectW, 8) CreateJobObjectW(const void *attrs, const u16 *name) {
    if (attrs || name) {
        SetLastError(50);
        return 0;
    }
    enter();
    for (unsigned i = 0; i < JOB_COUNT; ++i) {
        uintptr_t h = DISPATCH_JOB | (job_sequence++ & DISPATCH_ID_MASK);
        Job *j = jobs + h % JOB_COUNT;
        if (!j->handle) {
            *j = (Job){.handle = h};
            leave();
            return h;
        }
    }
    return job_failure(4);
}

int WIN(QueryInformationJobObject, 20)
QueryInformationJobObject(uintptr_t handle, u32 cls, void *out, u32 size, u32 *written) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    // Win64 JOBOBJECT_BASIC_LIMIT_INFORMATION and EXTENDED_LIMIT_INFORMATION.
    u32 need = cls == 2 ? 64 : cls == 9 ? 144 : 0;
    if (!need) return job_failure(50);
    if (!out || size < need) return job_failure(24);
    u32 flags = j->flags;
    leave();
    u32 *fields = out;
    for (unsigned i = 0; i < need / 4; ++i) fields[i] = 0;
    fields[4] = flags;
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
        if (!input || size != (cls == 2 ? 64 : 144)) return job_failure(24);
        u32 flags = ((const u32 *)input)[4];
        if (flags & ~(LIMIT_BREAKAWAY_OK | KILL_ON_CLOSE)) return job_failure(50);
        // An older kernel or a sandbox without process control cannot
        // enforce this policy. Never arm it based on a nonzero NTSTATUS.
        if ((flags & KILL_ON_CLOSE) && WxeTerminateChild(0, 0) != 2) return job_failure(50);
        j->flags = flags;
    } else {
        return job_failure(50);
    }
    leave();
    return 1;
}

int WIN(AssignProcessToJobObject, 8)
AssignProcessToJobObject(uintptr_t handle, uintptr_t process) {
    enter();
    Job *j = job_lookup(handle);
    Child *child = (process & 1) ? NULL : lookup(process);
    if (!j || !child) return job_failure(6);
    if (child->job || child->done) return job_failure(5);
    u32 status = WxePollChild(child->tid, &child->code, 0);
    if (status == 1) child->done = 1;
    if (status != 2) return job_failure(5);
    child->job = handle;
    child->open |= JOB_REF;
    ++j->active;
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
        if (!c->done && WxePollChild(c->tid, &c->code, 0) != 1) continue;
        c->done = 1;
        c->job = 0;
        c->open &= ~JOB_REF;
        --j->active;
        if (j->port) {
            PostQueuedCompletionStatus(j->port, 7, j->key, c->tid);
            if (!j->active) PostQueuedCompletionStatus(j->port, 4, j->key, 0);
        }
    }
    leave();
}

// TIDs here originate from WxeSpawnChild. The scheduler separately
// validates parentage and the PE process generation under its own lock.
static int terminate_members(uintptr_t handle, u32 code) {
    for (unsigned i = 0; i < COUNT; ++i) {
        Child *c = children + i;
        if (c->job == handle && !c->done && WxeTerminateChild(c->tid, code) != 1)
            return 0;
    }
    return 1;
}

int WIN(TerminateJobObject, 8) TerminateJobObject(uintptr_t handle, u32 code) {
    enter();
    if (!job_lookup(handle)) return job_failure(6);
    if (!terminate_members(handle, code)) return job_failure(5);
    leave();
    poll_jobs(0);
    return 1;
}

int close_job(uintptr_t handle) {
    enter();
    Job *j = job_lookup(handle);
    if (!j) return job_failure(6);
    if ((j->flags & KILL_ON_CLOSE) && !terminate_members(handle, 0)) return job_failure(5);
    for (unsigned i = 0; i < COUNT; ++i) {
        Child *c = children + i;
        if (c->job != handle) continue;
        c->job = 0;
        c->open &= ~JOB_REF;
        if (!c->open && !c->done) WxePollChild(c->tid, NULL, 1);
    }
    *j = (Job){0};
    leave();
    return 1;
}
