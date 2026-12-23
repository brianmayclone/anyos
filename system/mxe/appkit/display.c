// The connection to the desktop.
#include "display.h"
#include <errno.h>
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
void display_create(uint32_t window, int x, int y, int w, int h, uint32_t flags, const char *title) { size_t n = strnlen(title, 480); char b[512]; int32_t v[5] = {x, y, w, h, (int32_t)flags}; memcpy(b, v, sizeof v); memcpy(b + sizeof v, title, n); message(MESSAGE_CREATE, window, b, sizeof v + n, -1); }

// A number block, then text of any length.
// The desktop refuses longer ones and halves of a character.
static void described(uint32_t kind, uint32_t window, const int32_t *v, size_t count, const char *text) {
  size_t most = kind == MESSAGE_TEXT ? (1 << 20) - 64 : (1 << 18) - 64, n = strnlen(text, most), k = count * 4; if (n == most) while (n && (text[n] & 0xc0) == 0x80) n--; char *b = malloc(k + n); if (!b) return; memcpy(b, v, k); memcpy(b + k, text, n); message(kind, window, b, k + n, -1); free(b); }
void display_add(uint32_t control, uint32_t parent, int kind, int x, int y, int w, int h, const char *text) { described(MESSAGE_ADD, control, (int32_t[]){(int32_t)parent, kind, x, y, w, h}, 6, text); }
void display_text(uint32_t control, int what, const char *text) { described(MESSAGE_TEXT, control, (int32_t[]){what}, 1, text); }

void MXESetDisplay(int w, int h, int scale); // CoreGraphics
static void greeting(const Event *e) { const int32_t *v = e->v; if (v[0] == 1) { display.scale = v[1] >= 50 && v[1] <= 400 ? v[1] : 100; display.width = v[2]; display.height = v[3]; display.dark = v[4]; MXESetDisplay(display.width, display.height, display.scale); } else { display.x = v[1]; display.y = v[2]; display.w = v[3]; display.h = v[4]; } }
bool display_read(void) {
  if (!display.online) return false;
  for (;;) { if (room - have < 4096) { uint8_t *more = realloc(input, room + 65536); if (!more) break; input = more; room += 65536; } ssize_t r = recv(fd, input + have, room - have, MSG_DONTWAIT); if (r > 0) { have += (size_t)r; continue; } if (r < 0 && errno == EINTR) continue; if (r == 0 || errno != EAGAIN) gone(); break; }
  // A handler can start a loop of its own that comes back to here.
  while (have >= sizeof(Event)) { Event e; memcpy(&e, input, sizeof e); size_t text = (uint32_t)e.v[5], n = sizeof e + text; if (text > 1 << 20) { gone(); have = 0; break; } if (have < n) break; char *s = text ? strndup((char *)input + sizeof e, text) : NULL; memmove(input, input + n, have - n); have -= n; if (e.kind == EVENT_HELLO) greeting(&e); else if (handle) handle(&e, s ? s : ""); free(s); }
  return display.online;
}
bool display_open(void (*handler)(const Event *, const char *)) {
  handle = handler; if (fd >= 0) return display.online; const char *name = getenv("MXE_DISPLAY"); struct sockaddr_un a = {.sun_family = AF_UNIX}; if (!name || name[0] != '@' || strlen(name) >= sizeof a.sun_path) return false;
  memcpy(a.sun_path + 1, name + 1, strlen(name) - 1); fd = socket(AF_UNIX, SOCK_STREAM, 0); if (fd < 0) return false; if (connect(fd, (struct sockaddr *)&a, (socklen_t)(offsetof(struct sockaddr_un, sun_path) + strlen(name)))) { close(fd); fd = -1; return false; }
  unsetenv("MXE_DISPLAY"); display.online = true; display.w = 0; while (display.online && !display.w && wait_for(POLLIN)) display_read(); if (!display.w) { gone(); display.w = 1280; } return display.online;
}
int display_descriptor(void) { return fd; }

// For the frameworks that do not link with this one.
__attribute__((visibility("default"))) bool MXENotify(const char *title, const char *text) {
  if (!display.online) return false; size_t a = title ? strnlen(title, 400) : 0, b = text ? strnlen(text, 2000) : 0; while (a && a == 400 && (title[a] & 0xc0) == 0x80) a--; while (b && b == 2000 && (text[b] & 0xc0) == 0x80) b--;
  char m[2404]; if (a) memcpy(m, title, a); m[a] = 0x1f; if (b) memcpy(m + a + 1, text, b); display_send(MESSAGE_NOTE, 0, m, a + 1 + b); return true;
}

void surface_free(Surface *s) { if (s->pixels) munmap(s->pixels, s->size); memset(s, 0, sizeof *s); }
bool surface_resize(Surface *s, uint32_t window, int width, int height) {
  if (s->pixels && s->width == width && s->height == height) return true; if (width < 1 || height < 1 || width > 8192 || height > 8192) return false; size_t n = (size_t)width * (size_t)height * 4; int f = display.online ? _mxe_shared_memory(n) : -1; if (display.online && f < 0) return false;
  void *p = mmap(NULL, n, PROT_READ | PROT_WRITE, f < 0 ? MAP_PRIVATE | MAP_ANON : MAP_SHARED, f, 0); if (p == MAP_FAILED) { if (f >= 0) close(f); return false; } surface_free(s); *s = (Surface){p, width, height, n};
  if (f >= 0) { int32_t v[2] = {width, height}; message(MESSAGE_BUFFER, window, v, sizeof v, f); close(f); } return true;
}
