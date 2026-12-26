// MIT-SHM of the display server in LXE, without libraries.
//   linux_x11_shm                       the checks. As root also with a foreign segment
//   linux_x11_shm speed WIDTH HEIGHT N  whole pictures over the connection and in shared memory
#include <arpa/inet.h>
#include <netinet/tcp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/shm.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("X11SHM failed at line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

typedef struct { int fd; uint32_t base, limit, root; int depth; } Client;

static void out(Client* c, const void* p, size_t n) {
  while (n) { ssize_t k = write(c->fd, p, n); CHECK(k > 0); p = (const char*)p + k; n -= k; }
}
static void in(Client* c, void* p, size_t n) {
  while (n) { ssize_t k = read(c->fd, p, n); CHECK(k > 0); p = (char*)p + k; n -= k; }
}
static uint16_t half(const unsigned char* p) { uint16_t v; memcpy(&v, p, 2); return v; }
static uint32_t full(const unsigned char* p) { uint32_t v; memcpy(&v, p, 4); return v; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }

static Client join(void) {
  Client c = {0};
  const char* d = getenv("DISPLAY"); const char* colon = d ? strrchr(d, ':') : 0;
  CHECK(colon);
  const int display = atoi(colon + 1);
  if (colon == d) {
    struct sockaddr_un a = {AF_UNIX}; snprintf(a.sun_path, sizeof a.sun_path, "/tmp/.X11-unix/X%d", display);
    c.fd = socket(AF_UNIX, SOCK_STREAM, 0); CHECK(!connect(c.fd, (void*)&a, sizeof a));
  } else {
    struct sockaddr_in a = {AF_INET, htons(6000 + display), {htonl(INADDR_LOOPBACK)}};
    c.fd = socket(AF_INET, SOCK_STREAM, 0); CHECK(!connect(c.fd, (void*)&a, sizeof a));
    setsockopt(c.fd, IPPROTO_TCP, TCP_NODELAY, &(int){1}, 4);
  }
  uint16_t hello[6] = {'l', 11}; out(&c, hello, 12);
  unsigned char head[8]; in(&c, head, 8); CHECK(head[0] == 1);
  const int n = half(head + 6) * 4; unsigned char* info = malloc(n); in(&c, info, n);
  c.base = full(info + 4); c.limit = half(info + 18) * 4u;
  const unsigned char* screen = info + 32 + (half(info + 16) + 3) / 4 * 4 + info[21] * 8;
  c.root = full(screen); c.depth = screen[38];
  free(info);
  return c;
}

// The next answer, event or error. Exposures and the like do not matter.
static void packet(Client* c, unsigned char r[32], int event) {
  do in(c, r, 32); while (r[0] > 1 && (r[0] & 127) != event);
}
// GetInputFocus: 0, or the error of a request before it. *fault has its minor number.
static int settle(Client* c, int event, int* events) {
  uint32_t q = 43 | 1 << 16; out(c, &q, 4);
  int code = 0;
  for (unsigned char r[32];;) {
    packet(c, r, event);
    if (!r[0]) code = r[1];
    else if (r[0] == 1) return code;
    else if (events) ++*events;
  }
}

static int opcode, event, bad;
static void find(Client* c) {
  unsigned char q[16] = {98, 0, 4, 0, 7}; memcpy(q + 8, "MIT-SHM", 7); out(c, q, 16);
  unsigned char r[32]; packet(c, r, -1); CHECK(r[0] == 1 && r[8] == 1);
  opcode = r[9]; event = r[10]; bad = r[11];
  uint32_t v = opcode | 1 << 16; out(c, &v, 4); packet(c, r, -1);
  CHECK(r[0] == 1 && !r[1] && half(r + 8) == 1);
}
static void attach(Client* c, uint32_t xid, int id, int read_only) {
  uint32_t q[] = {opcode | 1 << 8 | 4 << 16, xid, id, read_only}; out(c, q, 16);
}
static void detach(Client* c, uint32_t xid) { uint32_t q[] = {opcode | 2 << 8 | 2 << 16, xid}; out(c, q, 8); }
static void put(Client* c, uint32_t where, uint32_t gc, uint32_t seg, uint32_t offset, int w, int h, int done) {
  uint32_t q[] = {opcode | 3 << 8 | 10 << 16, where, gc, w | h << 16, 0, w | h << 16, 0, c->depth | 2 << 8 | done << 16, seg, offset};
  out(c, q, 40);
}
static void get(Client* c, uint32_t where, uint32_t seg, uint32_t offset, int w, int h) {
  uint32_t q[] = {opcode | 4 << 8 | 8 << 16, where, 0, w | h << 16, ~0u, 2, seg, offset}; out(c, q, 32);
}
static void window(Client* c, int w, int h) {
  uint32_t create[] = {1 | 8 << 16, c->base, c->root, 0, w | h << 16, 1 << 16, 0, 0};
  uint32_t map[] = {8 | 2 << 16, c->base}, gc[] = {55 | 4 << 16, c->base + 1, c->base, 0};
  out(c, create, 32); out(c, map, 8); out(c, gc, 16); CHECK(!settle(c, -1, 0));
}
// anyOS has no IPC_STAT for 32-bit programs yet, so they skip this check.
#define ATTACHED(id, n) (sizeof(long) == 4 || attached(id) == (n))
static int attached(int id) { struct shmid_ds s; return shmctl(id, IPC_STAT, &s) ? -1 : (int)s.shm_nattch; }

static void checks(void) {
  enum { W = 64, H = 48, BYTES = W * H * 4 };
  Client a = join(), b = join();
  find(&a); window(&a, W, H);
  const uint32_t win = a.base, gc = a.base + 1, seg = a.base + 9;
  const int id = shmget(IPC_PRIVATE, 2 * BYTES, IPC_CREAT | 0600); CHECK(id >= 0);
  uint32_t* mine = shmat(id, 0, 0); CHECK(mine != (void*)-1);
  attach(&a, seg, id, 0); CHECK(!settle(&a, event, 0)); CHECK(ATTACHED(id, 2));
  // The usual way: nobody else can find it, but it works until the end.
  CHECK(!shmctl(id, IPC_RMID, 0));
  for (int i = 0; i < W * H; i++) mine[i] = i * 0x1234567u & 0xffffff;
  int events = 0;
  put(&a, win, gc, seg, 0, W, H, 1); CHECK(!settle(&a, event, &events)); CHECK(events == 1);
  unsigned char r[32]; get(&a, win, seg, BYTES, W, H); packet(&a, r, -1);
  CHECK(r[0] == 1 && r[1] == a.depth && !full(r + 4) && full(r + 12) == BYTES);
  for (int i = 0; i < W * H; i++) CHECK((mine[W * H + i] & 0xffffff) == mine[i]);
  // Errors, after which the connection goes on.
  put(&a, win, gc, seg, BYTES + 4, W, H, 0); CHECK(settle(&a, event, 0) == 10);
  put(&a, win, gc, seg, ~0u, W, H, 0); CHECK(settle(&a, event, 0) == 10);
  put(&a, win, gc, seg + 1, 0, W, H, 0); CHECK(settle(&a, event, 0) == bad);
  put(&a, win + 77, gc, seg, 0, W, H, 0); CHECK(settle(&a, event, 0) == 9);
  get(&a, win, seg, BYTES + 4, W, H); CHECK(settle(&a, event, 0) == 10);
  attach(&a, seg + 2, 0x7ffffff0, 0); CHECK(settle(&a, event, 0) == 10);
  // A second connection draws into the same window, then goes away.
  const int other = shmget(IPC_PRIVATE, BYTES, IPC_CREAT | 0600); CHECK(other >= 0);
  uint32_t* theirs = shmat(other, 0, 0); CHECK(theirs != (void*)-1);
  for (int i = 0; i < W * H; i++) theirs[i] = 0x00ff8800;
  attach(&b, b.base + 9, other, 1); put(&b, win, gc, b.base + 9, 0, W, H, 1);
  events = 0; CHECK(!settle(&b, event, &events)); CHECK(events == 1);
  get(&b, win, b.base + 9, 0, W, H); CHECK(settle(&b, event, 0) == 10);  // only for reading
  get(&a, win, seg, 0, W, H); packet(&a, r, -1); CHECK(r[0] == 1 && (mine[W * H - 1] & 0xffffff) == 0xff8800);
  CHECK(ATTACHED(other, 2)); close(b.fd);
  for (int i = 0; !ATTACHED(other, 1); i++) { CHECK(i < 100); usleep(50000); }
  detach(&a, seg); CHECK(!settle(&a, event, 0));
  shmdt(mine); CHECK(attached(id) < 0);
  detach(&a, seg); CHECK(settle(&a, event, 0) == bad);
  shmctl(other, IPC_RMID, 0); shmdt(theirs);
  // A program that is killed leaves nothing behind.
  const int left = shmget(IPC_PRIVATE, BYTES, IPC_CREAT | 0600); CHECK(left >= 0);
  fflush(stdout);
  const pid_t child = fork();
  if (!child) { Client c = join(); attach(&c, c.base + 9, left, 0); CHECK(!settle(&c, event, 0)); CHECK(ATTACHED(left, 1)); raise(9); }
  int status; waitpid(child, &status, 0); CHECK(WIFSIGNALED(status));
  for (int i = 0; !ATTACHED(left, 0); i++) { CHECK(i < 100); usleep(50000); }
  CHECK(!shmctl(left, IPC_RMID, 0));
  if (!getuid()) {
    int line[2]; CHECK(!pipe(line));
    const pid_t owner = fork();
    if (!owner) {
      CHECK(!setuid(4242)); int s = shmget(IPC_PRIVATE, BYTES, IPC_CREAT | 0600);
      CHECK(write(line[1], &s, 4) == 4); usleep(1500000); shmctl(s, IPC_RMID, 0); _exit(0);
    }
    int foreign; CHECK(read(line[0], &foreign, 4) == 4 && foreign >= 0);
    attach(&a, seg, foreign, 1); CHECK(settle(&a, event, 0) == 10);
    waitpid(owner, 0, 0);
  }
  printf("X11SHM_OK %d bits%s\n", (int)sizeof(void*) * 8, getuid() ? "" : ", foreign segment refused");
}

static void speed(int w, int h, int count) {
  Client c = join(); window(&c, w, h); find(&c); sleep(1);
  const int id = shmget(IPC_PRIVATE, 4l * w * h, IPC_CREAT | 0600); uint32_t* p = shmat(id, 0, 0); CHECK(p != (void*)-1);
  attach(&c, c.base + 9, id, 0); CHECK(!settle(&c, event, 0)); shmctl(id, IPC_RMID, 0);
  double wait = now();
  for (int i = 0; i < 1000; i++) CHECK(!settle(&c, event, 0));
  printf("X11SPEED a question and its answer: %.3f ms\n", (now() - wait) / 1000);
  const int most = (c.limit - 24) / (w * 4), rows = most < h ? most : h;  // as Mesa does it
  for (int round = 0; round < 3; round++) for (int shared = 0; shared < 2; shared++) {
    double sum = 0, slowest = 0;
    for (int i = 0; i < count; i++) {
      for (int k = 0; k < w * h; k++) p[k] = 0xff000000 | (uint32_t)(k + i * 0x40801);
      const double t = now();
      if (shared) put(&c, c.base, c.base + 1, c.base + 9, 0, w, h, 0);
      else for (int y = 0; y < h; y += rows) {
        const int k = h - y < rows ? h - y : rows;
        uint32_t q[] = {72 | 2 << 8 | (uint32_t)(6 + w * k) << 16, c.base, c.base + 1, w | k << 16, (uint32_t)y << 16, (uint32_t)c.depth << 8};
        out(&c, q, 24); out(&c, p + (long)y * w, 4ul * w * k);
      }
      CHECK(!settle(&c, event, 0));
      const double took = now() - t; sum += took; if (took > slowest) slowest = took;
    }
    printf("X11SPEED %dx%d %s: %.3f ms, slowest %.1f\n", w, h, shared ? "shared memory" : "connection   ", sum / count, slowest);
  }
}

int main(int n, char** v) {
  if (n > 4) speed(atoi(v[2]), atoi(v[3]), atoi(v[4])); else checks();
}
