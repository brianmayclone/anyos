// Ports between two processes: this program starts itself as the other one.
#include <crt_externs.h>
#include <fcntl.h>
#include <mach/mach.h>
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/event.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

extern kern_return_t mach_make_memory_entry_64(mach_port_t, uint64_t *, uint64_t, int, mach_port_t *, mach_port_t);
extern kern_return_t mach_vm_map(mach_port_t, uint64_t *, uint64_t, uint64_t, int, mach_port_t, uint64_t, int, int, int, int);
extern kern_return_t mach_vm_read_overwrite(mach_port_t, uint64_t, uint64_t, uint64_t, uint64_t *), pid_for_task(mach_port_t, int *);
extern kern_return_t mach_port_request_notification(mach_port_t, mach_port_t, int, unsigned, mach_port_t, unsigned, mach_port_t *);
extern int fileport_makeport(int, mach_port_t *), fileport_makefd(mach_port_t);
enum { MOVE_RECEIVE = 16, MOVE_SEND, MOVE_ONCE, COPY_SEND, MAKE_SEND, MAKE_ONCE, NO_SENDERS = 70, DEAD_NAME = 72, SEND_POSSIBLE = 75, PORT_FILTER = -8, SHARE = 0x400000, SIZE = 3 << 20 };
#pragma pack(push, 4)
typedef struct { mach_port_t name; uint32_t pad; uint16_t pad2; uint8_t right, type; } Right;
typedef struct { void *at; uint8_t free, copy, pad, type; uint32_t size; } Block;
typedef struct { mach_msg_header_t head; uint32_t parts; Right right[5]; Block block; int value; } Full;
typedef struct { mach_msg_header_t head; int value; } Small;
typedef struct { mach_msg_header_t head; uint32_t parts; Right right; int value; } One;
#pragma pack(pop)
static Right right(mach_port_t p, int how) { return (Right){.name = p, .right = (uint8_t)how}; }

static mach_port_t receiver(void) { mach_port_t p = 0; mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &p); return p; }
static int small(mach_port_t to, int how, mach_port_t reply, int reply_how, int value, int wait) {
    Small m = {.head = {.msgh_bits = (uint32_t)(how | reply_how << 8), .msgh_size = sizeof m, .msgh_remote_port = to, .msgh_local_port = reply, .msgh_id = 5}, .value = value};
    return mach_msg(&m.head, MACH_SEND_MSG | (wait < 0 ? 0 : MACH_SEND_TIMEOUT), sizeof m, 0, 0, (uint32_t)wait, 0);
}
// Receives into `room`; returns the number of the message or minus the error.
static int next(mach_port_t p, void *room, size_t size, int wait) {
    mach_msg_header_t *h = room; memset(room, 0, size); int r = mach_msg(h, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, (uint32_t)size, p, (uint32_t)wait, 0); return r ? -r : h->msgh_id;
}
static int one(mach_port_t to, mach_port_t what, int how, int value) {
    One m = {.head = {.msgh_bits = COPY_SEND | MACH_MSGH_BITS_COMPLEX, .msgh_size = sizeof m, .msgh_remote_port = to, .msgh_id = 6}, .parts = 1, .right = right(what, how), .value = value};
    return mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0);
}

static int other(const char *name) {
    mach_port_t service = 0, mine = receiver(), entry = 0, file = 0; semaphore_t s = 0; char room[256]; Small *in = (Small *)room;
    CHECK(bootstrap_look_up(bootstrap_port, name, &service) == 0 && service);
    uint64_t size = 8192, at = 0; CHECK(mach_vm_allocate(mach_task_self(), (mach_vm_address_t *)&at, size, VM_FLAGS_ANYWHERE) == 0); char *shared = (char *)at; strcpy(shared, "from the child");
    CHECK(mach_make_memory_entry_64(mach_task_self(), &size, at, 3 | SHARE, &entry, 0) == 0 && size == 8192 && !strcmp(shared, "from the child"));
    CHECK(semaphore_create(mach_task_self(), &s, 0, 0) == 0);
    int fds[2]; CHECK(pipe(fds) == 0 && fileport_makeport(fds[1], &file) == 0); close(fds[1]);
    int *big = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0); for (int i = 0; i < SIZE / 4; i++) big[i] = i * 7;
    Full m = {.head = {.msgh_bits = COPY_SEND | MAKE_ONCE << 8 | MACH_MSGH_BITS_COMPLEX, .msgh_size = sizeof m, .msgh_remote_port = service, .msgh_local_port = mine, .msgh_id = 7}, .parts = 6,
              .right = {right(mach_task_self(), COPY_SEND), right(mine, MAKE_SEND), right(entry, MOVE_SEND), right(s, COPY_SEND), right(file, COPY_SEND)}, .block = {.at = big, .free = 1, .type = 1, .size = SIZE}, .value = 42};
    CHECK(mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0) == 0);
    CHECK(semaphore_wait(s) == 0 && !strcmp(shared, "from the parent"));
    char text[8] = ""; CHECK(read(fds[0], text, 5) == 5 && !strcmp(text, "piped"));
    CHECK(next(mine, room, sizeof room, 5000) == 5 && in->value == 1); // over the right that works once
    // A receive right moves with the message that waits in it.
    One *o = (One *)room; CHECK(next(mine, room, sizeof room, 5000) == 6 && o->right.right == MOVE_RECEIVE && o->value == 2); mach_port_t moved = o->right.name;
    CHECK(next(moved, room, sizeof room, 5000) == 5 && in->value == 3); CHECK(next(moved, room, sizeof room, 5000) == 5 && in->value == 4);
    mach_port_t old = 0, note = receiver(); CHECK(mach_port_request_notification(mach_task_self(), moved, NO_SENDERS, 1, note, MAKE_ONCE, &old) == 0 && !old);
    CHECK(small(service, COPY_SEND, 0, 0, 5, -1) == 0); CHECK(next(note, room, sizeof room, 5000) == NO_SENDERS);
    // Its own port comes back under its own name.
    CHECK(next(mine, room, sizeof room, 5000) == 6 && o->right.name == mine);
    // The parent takes a right out of here, and puts one into a port that it makes here.
    mach_port_t taken = receiver(); unsigned refs = 9; mach_port_insert_right(mach_task_self(), taken, taken, MAKE_SEND); CHECK(small(service, COPY_SEND, 0, 0, (int)taken, -1) == 0);
    CHECK(small(service, COPY_SEND, 0, 0, (int)mach_thread_self(), -1) == 0);
    CHECK(next(taken, room, sizeof room, 5000) == 5 && in->value == 11); CHECK(mach_port_get_refs(mach_task_self(), taken, MACH_PORT_RIGHT_SEND, &refs) == 0 && refs == 0);
    CHECK(next(mine, room, sizeof room, 5000) == 5); mach_port_t made = (mach_port_t)in->value; CHECK(next(made, room, sizeof room, 0) == 6 && o->value == 12 && o->right.right == MOVE_SEND);
    CHECK(small(o->right.name, COPY_SEND, 0, 0, 13, -1) == 0); CHECK(mach_port_mod_refs(mach_task_self(), made, MACH_PORT_RIGHT_RECEIVE, -1) == 0);
    // The parent ends this process while it holds the port that both know.
    fflush(stdout); CHECK(small(service, COPY_SEND, 0, 0, checks * 100 + failures, -1) == 0); for (;;) pause();
}

// What a process may do with the ports of another one whose task port it has.
static void inside(mach_port_t task, mach_port_t to, mach_port_t service) {
    char room[256]; Small *in = (Small *)room; mach_port_t got = 0, made = 0, once = 0, back = receiver(); mach_msg_type_name_t kind = 0; mach_port_type_t type = 0;
    CHECK(next(service, room, sizeof room, 5000) == 5); mach_port_t theirs = (mach_port_t)in->value;
    CHECK(mach_port_type(task, theirs, &type) == 0 && type == (MACH_PORT_TYPE_RECEIVE | MACH_PORT_TYPE_SEND)); CHECK(mach_port_extract_right(task, 0x7fffff03, MOVE_SEND, &got, &kind) == 15);
    CHECK(mach_port_extract_right(task, theirs, MOVE_SEND, &got, &kind) == 0 && kind == MOVE_SEND); CHECK(mach_port_extract_right(task, theirs, MOVE_SEND, &once, &kind) == 17); CHECK(small(got, COPY_SEND, 0, 0, 11, -1) == 0);
    mach_port_limits_t limits = {1}; CHECK(mach_port_allocate(task, MACH_PORT_RIGHT_RECEIVE, &made) == 0 && made); CHECK(mach_port_set_attributes(task, made, MACH_PORT_LIMITS_INFO, (mach_port_info_t)&limits, MACH_PORT_LIMITS_INFO_COUNT) == 0);
    CHECK(next(service, room, sizeof room, 5000) == 5 && mach_port_extract_right(task, (mach_port_t)in->value, COPY_SEND, &got, &kind) == 0 && got && got != (mach_port_t)in->value); // a thread
    CHECK(mach_port_extract_right(task, made, MAKE_ONCE, &once, &kind) == 0 && kind == MOVE_ONCE);
    One m = {.head = {.msgh_bits = MOVE_ONCE | MACH_MSGH_BITS_COMPLEX, .msgh_size = sizeof m, .msgh_remote_port = once, .msgh_id = 6}, .parts = 1, .right = right(back, MAKE_SEND), .value = 12};
    CHECK(mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0) == 0); CHECK(small(to, COPY_SEND, 0, 0, (int)made, -1) == 0); CHECK(next(back, room, sizeof room, 5000) == 5 && in->value == 13);
    mach_port_t gone = 0; CHECK(mach_port_allocate(task, MACH_PORT_RIGHT_RECEIVE, &gone) == 0 && mach_port_mod_refs(task, gone, MACH_PORT_RIGHT_RECEIVE, -1) == 0 && mach_port_type(task, gone, &type) == 15);
}

// The queue takes the message along, and an answer never waits for room.
struct kevent64_s { uint64_t ident; int16_t filter; uint16_t flags; uint32_t fflags; int64_t data; uint64_t udata, ext[2]; };
extern int kevent64(int, const struct kevent64_s *, int, struct kevent64_s *, int, unsigned, const struct timespec *);
static void wakeups(void) {
    mach_port_t p = receiver(); int q = kqueue(); char room[64]; mach_msg_header_t *in = (mach_msg_header_t *)room;
    struct kevent64_s e = {.ident = p, .filter = PORT_FILTER, .flags = EV_ADD, .fflags = MACH_RCV_MSG, .udata = 9, .ext = {(uint64_t)room, sizeof room}};
    CHECK(kevent64(q, &e, 1, NULL, 0, 0, NULL) == 0); CHECK(kevent64(q, NULL, 0, &e, 1, 1, NULL) == 0);
    for (int i = 0; i < 40; i++) { mach_msg_header_t h = {.msgh_bits = MAKE_ONCE, .msgh_size = sizeof h, .msgh_remote_port = p, .msgh_id = i}; if (mach_msg(&h, MACH_SEND_MSG, sizeof h, 0, 0, 0, 0)) break; }
    int n = 0; for (; kevent64(q, NULL, 0, &e, 1, 1, NULL) == 1 && e.fflags == 0 && e.data == p && e.udata == 9 && e.ext[1] == sizeof *in + 8 && in->msgh_id == n; n++);
    CHECK(n == 40); close(q); mach_port_mod_refs(mach_task_self(), p, MACH_PORT_RIGHT_RECEIVE, -1);
}

// What becomes of the memory that a message points to.
typedef struct { mach_msg_header_t head; uint32_t parts; Block block; } Far;
static Far far(mach_port_t to, void *at, int gives) {
    return (Far){.head = {.msgh_bits = MAKE_SEND | 0x80000000, .msgh_size = sizeof(Far), .msgh_remote_port = to, .msgh_id = 9}, .parts = 1, .block = {.at = at, .free = (uint8_t)gives, .copy = 1, .type = 1, .size = 40000}};
}
static int there(void *p) { char c; uint64_t n = 0; return mach_vm_read_overwrite(mach_task_self(), (uint64_t)(uintptr_t)p, 1, (uint64_t)(uintptr_t)&c, &n) == 0; }
static void memory(void) {
    char *p = mmap(NULL, 40000, 3, MAP_ANON | MAP_PRIVATE, -1, 0); memset(p, 5, 40000); char room[256]; Far *in = (Far *)room;
    // Nobody receives: the memory stays with the sender, also when the message is cleaned up.
    mach_port_t gone = receiver(), to = gone; mach_port_insert_right(mach_task_self(), gone, gone, MAKE_SEND); mach_port_mod_refs(mach_task_self(), gone, MACH_PORT_RIGHT_RECEIVE, -1);
    Far m = far(to, p, 0); m.head.msgh_bits = COPY_SEND | 0x80000000; CHECK(mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0) == 0x10000003); mach_msg_destroy(&m.head); CHECK(there(p) && there(p + 39999) && p[39999] == 5);
    // It arrives as a copy that belongs to the receiver.
    mach_port_t here = receiver(); m = far(here, p, 0); CHECK(mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0) == 0 && there(p)); CHECK(next(here, room, sizeof room, 1000) == 9);
    char *copy = in->block.at; CHECK(copy != p && in->block.free == 1 && in->block.size == 40000 && copy[39999] == 5); mach_msg_destroy(&in->head); CHECK(!there(copy) && there(p));
    // Given away, it leaves the sender.
    m = far(here, p, 1); CHECK(mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0) == 0 && next(here, room, sizeof room, 1000) == 9 && in->block.free == 1 && ((char *)in->block.at)[0] == 5); mach_msg_destroy(&in->head); CHECK(!there(p) && !there(in->block.at));
}
// Who is told about room asks before the queue is full, or after a message was
// refused. In both cases the answer comes when somebody has read, not before.
static void room(void) {
  char r[256]; mach_port_t to = receiver(), note = receiver(), old = 0; const mach_port_t me = mach_task_self(); mach_port_insert_right(me, to, to, MAKE_SEND);
  for (int late = 0; late < 2; late++) {
    if (!late) CHECK(mach_port_request_notification(me, to, SEND_POSSIBLE, 0, note, MAKE_ONCE, &old) == 0 && !old);
    CHECK(next(note, r, sizeof r, 20) == -0x10004003);
    int sent = 0, e = 0; while (sent < 100 && !(e = small(to, COPY_SEND, 0, 0, 9, 0))) sent++; CHECK(sent == 5 && e == 0x10000004);
    if (late) CHECK(mach_port_request_notification(me, to, SEND_POSSIBLE, 0, note, MAKE_ONCE, &old) == 0 && !old);
    CHECK(next(note, r, sizeof r, 20) == -0x10004003); CHECK(next(to, r, sizeof r, 100) == 5); CHECK(next(note, r, sizeof r, 1000) == SEND_POSSIBLE);
    while (next(to, r, sizeof r, 0) == 5) {}
  }
  CHECK(mach_port_request_notification(me, to, SEND_POSSIBLE, 1, note, MAKE_ONCE, &old) == 0 && next(note, r, sizeof r, 1000) == SEND_POSSIBLE);
}

// The same between processes. The reader begins late.
static int reader(const char *name) {
  char r[256]; mach_port_t service = 0, mine = receiver(); if (bootstrap_look_up(bootstrap_port, name, &service) || one(service, mine, MAKE_SEND, 1)) return 1;
  usleep(300000); while (next(mine, r, sizeof r, 1000) == 5) {} return 0;
}
static void far_room(char *self) {
  char name[64], r[256]; snprintf(name, sizeof name, "org.anyos.room.%d", getpid()); mach_port_t service = 0, note = receiver(), old = 0; CHECK(bootstrap_check_in(bootstrap_port, name, &service) == 0);
  char *words[] = {self, "reader", name, NULL}; int child = 0, status = 1; CHECK(posix_spawn(&child, self, NULL, NULL, words, *_NSGetEnviron()) == 0);
  CHECK(next(service, r, sizeof r, 5000) == 6); const mach_port_t to = ((One *)r)->right.name;
  CHECK(mach_port_request_notification(mach_task_self(), to, SEND_POSSIBLE, 0, note, MAKE_ONCE, &old) == 0 && !old); CHECK(next(note, r, sizeof r, 20) == -0x10004003);
  int sent = 0, e = 0; while (sent < 100000 && !(e = small(to, COPY_SEND, 0, 0, 9, 0))) sent++; CHECK(sent >= 5 && e == 0x10000004);
  // Another request must not take the first one away.
  CHECK(mach_port_request_notification(mach_task_self(), to, DEAD_NAME, 0, note, MAKE_ONCE, &old) == 0 && !old);
  CHECK(next(note, r, sizeof r, 5000) == SEND_POSSIBLE); CHECK(small(to, COPY_SEND, 0, 0, 9, 0) == 0);
  CHECK(waitpid(child, &status, 0) == child && status == 0); CHECK(next(note, r, sizeof r, 5000) == DEAD_NAME);
}

// A queue made for one wait. What it watched goes with it.
static void short_queues(void) {
    mach_port_t p = receiver(); int first = dup(0), last; close(first);
    for (int i = 0; i < 50; i++) {
        int q = kqueue(); struct kevent e; EV_SET(&e, p, PORT_FILTER, EV_ADD, 0, 0, NULL);
        if (kevent(q, &e, 1, NULL, 0, NULL) != 0 || close(q) != 0) CHECK(!"a queue for one wait");
    }
    last = dup(0); CHECK(last == first); close(last);
    CHECK(close(-1) == -1);
}

// Shared memory takes no descriptor on a Mac, and a browser makes more pieces at once than a process may have open files.
static void many(void) {
    extern kern_return_t task_name_for_pid(mach_port_t, int, mach_port_t *); mach_port_t own = 0, parent = 1; int named = 0;
    CHECK(task_name_for_pid(mach_task_self(), getpid(), &own) == 0 && pid_for_task(own, &named) == 0 && named == getpid() && task_name_for_pid(mach_task_self(), getppid(), &parent) == 5 && !parent);
    enum { MANY = 1500 }; static mach_port_t piece[MANY]; int made = 0, good = 0, low = open("/dev/null", 0); close(low);
    for (int i = 0; i < MANY; i++) { uint64_t size = 16384; made += mach_make_memory_entry_64(mach_task_self(), &size, 0, 0x20003, &piece[i], 0) == 0; }
    if (made != MANY) printf("ports: %d of %d pieces of shared memory\n", made, MANY);
    CHECK(made == MANY); int next = open("/dev/null", 0); CHECK(next == low); close(next);
    for (int i = 0; i < made; i++) { uint64_t at = 0; if (mach_vm_map(mach_task_self(), &at, 16384, 0, VM_FLAGS_ANYWHERE, piece[i], 0, 0, 3, 3, 0)) continue; *(int *)at = i; good += *(int *)at == i; munmap((void *)at, 16384); }
    CHECK(good == MANY); for (int i = 0; i < made; i++) mach_port_deallocate(mach_task_self(), piece[i]);
}
int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (argc > 2) return reader(argv[2]);
    if (argc > 1) return other(argv[1]);
    wakeups(); short_queues(); memory(); many(); room(); far_room(argv[0]);
    char name[64]; snprintf(name, sizeof name, "org.anyos.test.ports.%d", getpid()); mach_port_t service = 0, none = 0;
    CHECK(bootstrap_look_up(bootstrap_port, name, &none) == 1102); CHECK(bootstrap_check_in(bootstrap_port, name, &service) == 0);
    pid_t child = 0; char *args[] = {argv[0], name, NULL}; CHECK(posix_spawn(&child, argv[0], NULL, NULL, args, *_NSGetEnviron()) == 0);
    // An event queue tells of the message.
    int q = kqueue(); struct kevent e; EV_SET(&e, service, PORT_FILTER, EV_ADD, 0, 0, NULL); struct timespec long_ = {15, 0}, now = {0, 0};
    CHECK(kevent(q, &e, 1, NULL, 0, NULL) == 0); CHECK(kevent(q, NULL, 0, &e, 1, &long_) == 1 && e.ident == service && e.filter == PORT_FILTER && (mach_port_t)e.data == service);
    char room[512]; Full *m = (Full *)room; Small *in = (Small *)room; memset(room, 0, sizeof room);
    CHECK(mach_msg(&m->head, MACH_RCV_MSG | MACH_RCV_LARGE, 0, sizeof *m - 8, service, 0, 0) == 0x10004004); // too small, it stays
    CHECK(mach_msg(&m->head, MACH_RCV_MSG | 3 << 24, 0, sizeof room, service, 0, 0) == 0 && m->head.msgh_id == 7 && m->value == 42 && m->parts == 6);
    CHECK(kevent(q, NULL, 0, &e, 1, &now) == 0);
    uint32_t *trailer = (uint32_t *)(room + m->head.msgh_size); CHECK(trailer[1] == 52 && trailer[3] == getuid() && trailer[10] == (uint32_t)child);
    int pid = 0; CHECK(pid_for_task(m->right[0].name, &pid) == 0 && pid == child && m->right[0].name != mach_task_self());
    mach_port_t task = m->right[0].name, to = m->right[1].name, once = m->head.msgh_remote_port, entry = m->right[2].name; semaphore_t s = m->right[3].name; int file = fileport_makefd(m->right[4].name);
    CHECK(m->right[1].right == MOVE_SEND && MACH_MSGH_BITS_REMOTE(m->head.msgh_bits) == MOVE_ONCE && file >= 0);
    int *big = m->block.at, good = m->block.size == SIZE; for (int i = 0; good && i < SIZE / 4; i++) good = big[i] == i * 7; CHECK(good); munmap(big, SIZE);
    uint64_t at = 0; CHECK(mach_vm_map(mach_task_self(), &at, 8192, 0xffff, VM_FLAGS_ANYWHERE, entry, 0, 0, 3, 3, 0) == 0 && !(at & 0xffff) && !strcmp((char *)at, "from the child"));
    // Another entry of the same memory, with which nobody can write.
    mach_port_t look = 0; uint64_t size = 8192, seen = 0; CHECK(mach_make_memory_entry_64(mach_task_self(), &size, 0, 1, &look, entry) == 0);
    CHECK(mach_vm_map(mach_task_self(), &seen, 8192, 0, VM_FLAGS_ANYWHERE, look, 0, 0, 3, 3, 0) == 17 && mach_vm_map(mach_task_self(), &seen, 8192, 0, VM_FLAGS_ANYWHERE, look, 0, 0, 1, 1, 0) == 0);
    strcpy((char *)at, "from the parent"); CHECK(!strcmp((char *)seen, "from the parent")); CHECK(semaphore_signal(s) == 0); CHECK(write(file, "piped", 5) == 5); close(file);
    CHECK(small(once, MOVE_ONCE, 0, 0, 1, -1) == 0); CHECK(once != to && small(once, MOVE_ONCE, 0, 0, 1, 0) == 0x10000003);
    mach_port_t moved = receiver(); mach_port_insert_right(mach_task_self(), moved, moved, MAKE_SEND); CHECK(small(moved, COPY_SEND, 0, 0, 3, -1) == 0);
    CHECK(one(to, moved, MOVE_RECEIVE, 2) == 0); CHECK(small(moved, COPY_SEND, 0, 0, 4, -1) == 0);
    CHECK(next(service, room, sizeof room, 5000) == 5 && in->value == 5); usleep(50000); CHECK(mach_port_deallocate(mach_task_self(), moved) == 0);
    CHECK(one(to, to, COPY_SEND, 0) == 0); inside(task, to, service); CHECK(next(service, room, sizeof room, 5000) == 5); int result = in->value; checks += result / 100; failures += result % 100; CHECK(result >= 1700);
    // Who asked before the receive right went to another process still hears of its end.
    mach_port_t gone = receiver(), told = receiver(), before = 0; mach_port_insert_right(mach_task_self(), gone, gone, MAKE_SEND);
    CHECK(mach_port_request_notification(mach_task_self(), gone, DEAD_NAME, 0, told, MAKE_ONCE, &before) == 0 && !before); CHECK(one(to, gone, MOVE_RECEIVE, 2) == 0); CHECK(next(told, room, sizeof room, 50) == -0x10004003);
    // The kernel takes packets of 16 KB. Larger messages find another way.
    static struct { mach_msg_header_t head; char body[24000]; } wide; wide.head.msgh_bits = COPY_SEND; wide.head.msgh_size = sizeof wide; wide.head.msgh_remote_port = to; wide.head.msgh_id = 9;
    CHECK(mach_msg(&wide.head, MACH_SEND_MSG | MACH_SEND_TIMEOUT, sizeof wide, 0, 0, 5000, 0) == 0);
    // The queue of a port that nobody reads is full at some time, but not at once.
    int sent = 0, r = 0; while (sent < 100000 && !(r = small(to, COPY_SEND, 0, 0, 9, 0))) sent++; CHECK(sent >= 5 && r == 0x10000004);
    mach_port_t note = receiver(), old = 0; CHECK(mach_port_request_notification(mach_task_self(), to, DEAD_NAME, 0, note, MAKE_ONCE, &old) == 0);
    CHECK(next(note, room, sizeof room, 50) == -0x10004003); kill(child, SIGKILL); int status = 0; waitpid(child, &status, 0);
    CHECK(next(told, room, sizeof room, 5000) == DEAD_NAME); CHECK(next(note, room, sizeof room, 5000) == DEAD_NAME); CHECK(small(to, COPY_SEND, 0, 0, 9, 0) == 0x10000003); mach_port_t none2 = 0; CHECK(mach_port_allocate(task, MACH_PORT_RIGHT_RECEIVE, &none2) == 0x10000003);
    printf("ports: %d checks, %d failures\n", checks, failures); return failures != 0;
}
