// SPDX-License-Identifier: MIT
// WTSEnumerateProcesses: the programs that Tool Help shows, with session and
// user. Included by token.c.
#pragma once
DISPATCH_IMPORT uintptr_t __stdcall CreateToolhelp32Snapshot(u32, u32);
DISPATCH_IMPORT int __stdcall Process32FirstW(uintptr_t, void *);
DISPATCH_IMPORT int __stdcall Process32NextW(uintptr_t, void *);
DISPATCH_IMPORT uintptr_t __stdcall OpenProcess(u32, int, u32);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
int __stdcall ProcessIdToSessionId(u32, u32 *);
typedef struct {
    u32 size, usage, pid;
    uintptr_t heap;
    u32 module, threads, parent;
    int priority;
    u32 flags;
    u16 name[260];
} ListedProcess;
typedef struct {
    u32 session, pid;
    void *name; // u16 or char
    void *user; // SID, NULL when the caller may not know it
} SessionProcess;
enum { LISTED_SID = 68 };

// The user of a process, as far as the caller may ask for it.
static u32 listed_user(u32 pid, u8 *sid) {
    uintptr_t token = 0, process = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
    u32 used = 0;
    struct { const u8 *sid; u32 attributes; u8 bytes[LISTED_SID]; } user;
    if (!process) return 0;
    if (OpenProcessToken(process, 8, &token)) {
        if (GetTokenInformation(token, 1, (u32 *)(void *)&user, sizeof user, &used)) {
            used = 8u + 4u * user.sid[1];
            for (u32 i = 0; i < used; ++i) sid[i] = user.sid[i];
        } else used = 0;
        CloseHandle(token);
    }
    CloseHandle(process);
    return used;
}

static int listed_processes(uintptr_t server, u32 reserved, u32 version, SessionProcess **out, u32 *count, int wide) {
    if (!out || !count || reserved || version != 1) return error(87);
    if (server) return error(50);
    uintptr_t list = CreateToolhelp32Snapshot(2, 0);
    if (list == UINTPTR_MAX) return 0;
    ListedProcess entry = {0};
    entry.size = sizeof entry;
    u32 n = 0, units = 0;
    for (int more = Process32FirstW(list, &entry); more; more = Process32NextW(list, &entry)) {
        ++n;
        for (u32 i = 0; i < 260 && entry.name[i]; ++i) ++units;
        ++units;
    }
    // One allocation for records, users and names. An ANSI name can take
    // three bytes for each unit.
    SessionProcess *records = sid_alloc(n * (sizeof *records + LISTED_SID) + units * 3 + 2);
    if (!records) {
        CloseHandle(list);
        return error(8);
    }
    u8 *sids = (u8 *)(records + n), *text = sids + n * LISTED_SID;
    u32 done = 0, room = units * 3;
    for (int more = Process32FirstW(list, &entry); more && done < n; more = Process32NextW(list, &entry), ++done) {
        SessionProcess *r = records + done;
        u32 length = 0, bytes;
        while (length < 259 && entry.name[length]) ++length;
        entry.name[length] = 0;
        r->pid = entry.pid;
        if (!ProcessIdToSessionId(entry.pid, &r->session)) r->session = 0;
        r->user = listed_user(entry.pid, sids) ? sids : NULL;
        r->name = text;
        if (wide) {
            bytes = 2 * (length + 1);
            for (u32 i = 0; i <= length; ++i) ((u16 *)(void *)text)[i] = entry.name[i];
        } else {
            bytes = (u32)WideCharToMultiByte(0, 0, entry.name, -1, (char *)text, (int)room, NULL, NULL);
            if (!bytes) *text = 0, bytes = 1;
        }
        text += bytes, room -= bytes, sids += LISTED_SID;
    }
    CloseHandle(list);
    *out = records;
    *count = done;
    return 1;
}
int WIN(WTSEnumerateProcessesW, 20)
WTSEnumerateProcessesW(uintptr_t server, u32 reserved, u32 version, SessionProcess **out, u32 *count) {
    return listed_processes(server, reserved, version, out, count, 1);
}
int WIN(WTSEnumerateProcessesA, 20)
WTSEnumerateProcessesA(uintptr_t server, u32 reserved, u32 version, SessionProcess **out, u32 *count) {
    return listed_processes(server, reserved, version, out, count, 0);
}
