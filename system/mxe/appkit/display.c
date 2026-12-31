// The connection to the desktop.
#include "display.h"
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

// Of the host: an open file without a name that lies in memory.
extern int _mxe_shared_memory(size_t size);

Screen display = {.scale = 100, .width = 1280, .height = 800, .w = 1280, .h = 800};
static int fd = -1;
static void (*handle)(const Event *, const char *);
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static uint8_t *input;
static size_t have, room;
static char elsewhere[96];

static void gone(void) { display.online = false; if (fd >= 0) shutdown(fd, SHUT_RDWR); }
static bool wait_for(short what) { struct pollfd p = {fd, what, 0}; int r; while ((r = poll(&p, 1, 10000)) < 0 && errno == EINTR); return r > 0; }

// Writes all, with a descriptor at the first byte.
static void put(const void *data, size_t n, int pass) {
  const char *p = data; while (n && display.online) {
    struct iovec part = {(void *)p, n}; union { struct cmsghdr h; char room[CMSG_SPACE(sizeof(int))]; } c; struct msghdr m = {.msg_iov = &part, .msg_iovlen = 1};
    if (pass >= 0) { memset(&c, 0, sizeof c); m.msg_control = &c; m.msg_controllen = CMSG_SPACE(sizeof(int)); c.h.cmsg_len = CMSG_LEN(sizeof(int)); c.h.cmsg_level = SOL_SOCKET; c.h.cmsg_type = SCM_RIGHTS; memcpy(CMSG_DATA(&c.h), &pass, sizeof pass); }
    ssize_t r = sendmsg(fd, &m, MSG_NOSIGNAL); if (r > 0) { p += r; n -= (size_t)r; pass = -1; } else if (r < 0 && errno == EINTR) continue; else if (r < 0 && errno == EAGAIN && wait_for(POLLOUT)) continue; else gone();
  }
}
static void message(uint32_t kind, uint32_t window, const void *data, size_t n, int pass) {
  if (!display.online || n > 1 << 20) return; uint32_t head[3] = {kind, window, (uint32_t)n}; pthread_mutex_lock(&lock); put(head, sizeof head, pass); put(data, n, -1); pthread_mutex_unlock(&lock);
}
void display_send(uint32_t kind, uint32_t window, const void *data, size_t n) { message(kind, window, data, n, -1); }
void display_words(uint32_t kind, uint32_t window, int count, ...) { int32_t v[8]; va_list a; va_start(a, count); for (int i = 0; i < count && i < 8; i++) v[i] = va_arg(a, int); va_end(a); message(kind, window, v, (size_t)count * 4, -1); }
// A program may give a window its size later; the desktop takes none without one.
void display_create(uint32_t window, int x, int y, int w, int h, uint32_t flags, const char *title) { size_t n = strnlen(title, 480); char b[512]; int32_t v[5] = {x, y, w > 1 ? w : 1, h > 1 ? h : 1, (int32_t)flags}; memcpy(b, v, sizeof v); memcpy(b + sizeof v, title, n); message(MESSAGE_CREATE, window, b, sizeof v + n, -1); }

// A number block, then text of any length.
// The desktop refuses longer ones and halves of a character.
static void described(uint32_t kind, uint32_t window, const int32_t *v, size_t count, const char *text) {
  size_t most = kind == MESSAGE_TEXT ? (1 << 20) - 64 : (1 << 18) - 64, n = strnlen(text, most), k = count * 4; if (n == most) while (n && (text[n] & 0xc0) == 0x80) n--; char *b = malloc(k + n); if (!b) return; memcpy(b, v, k); memcpy(b + k, text, n); message(kind, window, b, k + n, -1); free(b); }
void display_add(uint32_t control, uint32_t parent, int kind, int x, int y, int w, int h, const char *text) { described(MESSAGE_ADD, control, (int32_t[]){(int32_t)parent, kind, x, y, w, h}, 6, text); }
void display_text(uint32_t control, int what, const char *text) { described(MESSAGE_TEXT, control, (int32_t[]){what}, 1, text); }

// Key numbers of macOS by the scan codes of PC keyboards.
const uint8_t mac_code[87] = {255, 53, 18, 19, 20, 21, 23, 22, 26, 28, 25, 29, 27, 24, 51, 48, 12, 13, 14, 15, 17, 16, 32, 34, 31, 35, 33, 30, 36, 59, 0, 1, 2, 3, 5, 4, 38, 40, 37, 41, 39, 50, 56, 42, 6, 7, 8, 9, 11, 45, 46, 43, 47, 44, 60, 67, 58, 49, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 10};
__attribute__((visibility("default"))) Keys MXEKeys;
// The text has as many characters for each layer as the desktop says.
static void layout(uint32_t number, size_t each, const char *text) {
  Keys k = {number, {{0}}}; size_t at = 0; const uint8_t *s = (const uint8_t *)text;
  while (*s && each && at < each * 4) { uint32_t c = *s++; int more = c >= 0xf0 ? 3 : c >= 0xe0 ? 2 : c >= 0xc0 ? 1 : 0; if (more) c &= 0x3f >> more; while (more-- && (*s & 0xc0) == 0x80) c = c << 6 | (*s++ & 0x3f); size_t key = at % each; if (key < sizeof mac_code && mac_code[key] < 128 && c > ' ' && c < 0x10000) k.layer[at / each][mac_code[key]] = (uint16_t)c; at++; }
  k.layer[0][49] = k.layer[1][49] = ' '; MXEKeys = k;
}
// Without a desktop: the American layout.
__attribute__((constructor)) static void american(void) {
  layout(0, 58, "  1234567890-=  qwertyuiop[]  asdfghjkl;'` \\zxcvbnm,./    " "  !@#$%^&*()_+  QWERTYUIOP{}  ASDFGHJKL:\"~ |ZXCVBNM<>?    ");
}
void MXESetDisplay(int w, int h, int scale); // CoreGraphics
// The program may want another look than the desktop has.
static bool desktop_dark; static int wanted;
static void look(void) { display.dark = wanted ? wanted == 1 : desktop_dark; }
void display_look(int wish) {
  uint32_t v = (uint32_t)wish; wanted = wish; look();
  if (display.online) display_send(MESSAGE_APPEARANCE, 0, &v, sizeof v);
}
static void greeting(const Event *e) { const int32_t *v = e->v; if (v[0] == 3) display.microphone = v[1]; else if (v[0] == 1) { display.scale = v[1] >= 50 && v[1] <= 400 ? v[1] : 100; display.width = v[2]; display.height = v[3]; desktop_dark = v[4]; look(); MXESetDisplay(display.width, display.height, display.scale); } else { display.x = v[1]; display.y = v[2]; display.w = v[3]; display.h = v[4]; } }
bool display_read(void) {
  if (!display.online) return false;
  for (;;) { if (room - have < 4096) { uint8_t *more = realloc(input, room + 65536); if (!more) break; input = more; room += 65536; } ssize_t r = recv(fd, input + have, room - have, MSG_DONTWAIT); if (r > 0) { have += (size_t)r; continue; } if (r < 0 && errno == EINTR) continue; if (r == 0 || errno != EAGAIN) gone(); break; }
  // A handler can start a loop of its own that comes back to here.
  while (have >= sizeof(Event)) { Event e; memcpy(&e, input, sizeof e); size_t text = (uint32_t)e.v[5], n = sizeof e + text; if (text > 1 << 20) { gone(); have = 0; break; } if (have < n) break; char *s = text ? strndup((char *)input + sizeof e, text) : NULL; memmove(input, input + n, have - n); have -= n; if (e.kind == EVENT_HELLO) greeting(&e); else if (e.kind == EVENT_ELSEWHERE) strlcpy(elsewhere, s ? s : "", sizeof elsewhere); else if (e.kind == EVENT_LAYOUT) layout((uint32_t)e.v[0], (size_t)e.v[1], s ? s : ""); else if (handle) handle(&e, s ? s : ""); free(s); }
  return display.online;
}
// The name is that of an abstract socket. The desktop can take a moment to listen.
static bool reach(const char *name, int tries) {
  struct sockaddr_un a = {.sun_family = AF_UNIX}; size_t n = strlen(name); if (name[0] != '@' || n >= sizeof a.sun_path) return false;
  memcpy(a.sun_path + 1, name + 1, n - 1); if ((fd = socket(AF_UNIX, SOCK_STREAM, 0)) < 0) return false;
  do { if (!connect(fd, (struct sockaddr *)&a, (socklen_t)(offsetof(struct sockaddr_un, sun_path) + n))) { fcntl(fd, F_SETFD, FD_CLOEXEC); return display.online = true; } } while (--tries > 0 && !usleep(5000));
  close(fd); fd = -1; return false;
}
static void greeted(void) { while (display.online && !display.w && !elsewhere[0] && wait_for(POLLIN)) display_read(); }
bool display_open(void (*handler)(const Event *, const char *)) {
  handle = handler; if (fd >= 0) return display.online; const char *name = getenv("MXE_DISPLAY"); if (!name || !reach(name, 1)) return false;
  // The first program of all has the connection. Those that it starts are sent to one of their own.
  display.w = 0; greeted(); if (elsewhere[0]) { close(fd); fd = -1; have = 0; display.online = false; char next[sizeof elsewhere]; memcpy(next, elsewhere, sizeof next); elsewhere[0] = 0; if (reach(next, 1000)) greeted(); }
  if (!display.w) { gone(); display.w = 1280; } if (wanted) display_look(wanted); return display.online;
}
int display_descriptor(void) { return fd; }

// For the frameworks that do not link with this one.
__attribute__((visibility("default"))) bool MXENotify(const char *title, const char *text) {
  if (!display.online) return false; size_t a = title ? strnlen(title, 400) : 0, b = text ? strnlen(text, 2000) : 0; while (a && a == 400 && (title[a] & 0xc0) == 0x80) a--; while (b && b == 2000 && (text[b] & 0xc0) == 0x80) b--;
  char m[2404]; if (a) memcpy(m, title, a); m[a] = 0x1f; if (b) memcpy(m + a + 1, text, b); display_send(MESSAGE_NOTE, 0, m, a + 1 + b); return true;
}

bool display_print(const void *data, size_t n, int copies) {
  size_t room = (n + 3) & ~3ul; int f = display.online && n ? _mxe_shared_memory(room) : -1; if (f < 0) return false; void *p = mmap(NULL, room, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0); if (p == MAP_FAILED) { close(f); return false; }
  memcpy(p, data, n); munmap(p, room); int32_t v[2] = {(int32_t)n, copies}; message(MESSAGE_SPOOL, 0, v, sizeof v, f); close(f); return display.online;
}
// The microphone, for CoreAudio and AudioUnit. The desktop asks the user and
// then writes frames into a ring; bin/mxe/src/microphone.rs describes it. One
// recording serves all parts of the program that listen.
__attribute__((visibility("default"))) bool MXEMicrophone(void) { return display.online && display.microphone; }
__attribute__((visibility("default"))) const uint32_t *MXEListen(bool on) {
  static pthread_mutex_t own = PTHREAD_MUTEX_INITIALIZER; static uint32_t *ring; static int memory = -1, users; const size_t n = (16 + 65536) * 4; const uint32_t *r = NULL; pthread_mutex_lock(&own);
  if (!on) { if (users && !--users) display_words(MESSAGE_RECORD, 0, 1, 0); }
  else if (MXEMicrophone()) {
    if (!ring && (memory = _mxe_shared_memory(n)) >= 0) { void *p = mmap(NULL, n, PROT_READ | PROT_WRITE, MAP_SHARED, memory, 0); if (p != MAP_FAILED) ring = p; else { close(memory); memory = -1; } }
    if (ring) { if (!users++) { int32_t v = 1; __atomic_store_n(ring, 0, __ATOMIC_RELEASE); message(MESSAGE_RECORD, 0, &v, sizeof v, memory); } r = ring; }
  }
  pthread_mutex_unlock(&own); return r;
}
// A password for the keyring or from it; bin/mxe/src/secrets.rs describes the
// memory. Returns the state there, 0 without a desktop. The caller frees `out`.
__attribute__((visibility("default"))) int MXESecret(int what, uint32_t *number, const void *data, size_t n, void **out, size_t *length) {
  enum { HEAD = 16, ROOM = 16384, FAILED = 2, BEGUN = 4, GIVEN_UP = 5 };
  *out = NULL; *length = 0;
  if (!display.online) return 0;
  if (n > ROOM) return FAILED;
  int f = _mxe_shared_memory(HEAD + ROOM);
  if (f < 0) return FAILED;
  uint32_t *p = mmap(NULL, HEAD + ROOM, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0), state = 0;
  if (p == MAP_FAILED) { close(f); return FAILED; }
  if (n) memcpy(p + 4, data, n);
  int32_t v[3] = {what, (int32_t)*number, (int32_t)n};
  message(MESSAGE_SECRET, 0, v, sizeof v, f); close(f);
  for (int i = 0; display.online; i++) {
    state = __atomic_load_n(p, __ATOMIC_ACQUIRE);
    if (state && state != BEGUN) break;
    // Once the desktop has begun, only its answer tells what became of it.
    if (!state && i > 50000 && __atomic_compare_exchange_n(p, &state, GIVEN_UP, false, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) { state = GIVEN_UP; break; }
    usleep(200);
  }
  if (state == 1) {
    size_t m = p[2] <= ROOM ? p[2] : 0; *number = p[1];
    if ((*out = malloc(m + 1))) { memcpy(*out, p + 4, m); *length = m; }
  }
  // Without an answer the other side may still read it.
  const bool answered = state && state < BEGUN; if (answered || state == GIVEN_UP) memset_s(p + 4, ROOM, 0, ROOM);
  munmap(p, HEAD + ROOM); return answered ? state : FAILED;
}
void surface_free(Surface *s) { if (s->pixels) munmap(s->pixels, s->size); memset(s, 0, sizeof *s); }
bool surface_resize(Surface *s, uint32_t window, int width, int height) {
  if (s->pixels && s->width == width && s->height == height) return true; if (width < 1 || height < 1 || width > 8192 || height > 8192) return false; size_t n = (size_t)width * (size_t)height * 4; int f = display.online ? _mxe_shared_memory(n) : -1; if (display.online && f < 0) return false;
  void *p = mmap(NULL, n, PROT_READ | PROT_WRITE, f < 0 ? MAP_PRIVATE | MAP_ANON : MAP_SHARED, f, 0); if (p == MAP_FAILED) { if (f >= 0) close(f); return false; } surface_free(s); *s = (Surface){p, width, height, n};
  if (f >= 0) { int32_t v[2] = {width, height}; message(MESSAGE_BUFFER, window, v, sizeof v, f); close(f); } return true;
}

// The desktop draws into memory of both and sets the word behind it. Its answer
// does not go through the events, so nothing of the program runs meanwhile.
uint32_t *display_picture(int kind, int value, int look, uint32_t color, int w, int h, int width, int height, const char *text) {
  if (!display.online || w < 1 || h < 1 || width < 1 || height < 1 || width > 8192 || height > 8192 || width * height > 1 << 22) return NULL;
  size_t count = (size_t)width * (size_t)height, n = (count + 1) * 4, t = strnlen(text, 1024); if (t == 1024) t = 0; int f = _mxe_shared_memory(n); if (f < 0) return NULL;
  uint32_t *p = mmap(NULL, n, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0), *r = NULL; if (p == MAP_FAILED) { close(f); return NULL; }
  char b[32 + 1024]; int32_t v[8] = {kind, value, look, (int32_t)color, w, h, width, height}; memcpy(b, v, sizeof v); memcpy(b + sizeof v, text, t); message(MESSAGE_DRAW, 0, b, sizeof v + t, f); close(f);
  uint32_t done = 0; for (int i = 0; i < 20000 && display.online && !(done = __atomic_load_n(p + count, __ATOMIC_ACQUIRE)); i++) usleep(100);
  if (done == 1 && (r = malloc(count * 4))) memcpy(r, p, count * 4); munmap(p, n); return r;
}
