// Short messages without contents under a name, with a number that stays with
// the name. They reach the program itself: nothing of the system sends any.
#include <Block.h>
#include <arpa/inet.h>
#include <fcntl.h>
#include <notify.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define EXPORT __attribute__((visibility("default")))

struct name { struct name *next; char *text; uint64_t state; unsigned posts, users; };
struct listener {
  struct listener *next; struct name *name; int token, held, sig, in, out; unsigned seen; bool late, shares;
  dispatch_queue_t queue; notify_handler_t handler;
};
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static struct name *names;
static struct listener *listeners;
static int last_token;

static struct listener *with(int token) {
  struct listener *l = listeners;
  while (l && l->token != token) l = l->next;
  return l;
}
static struct name *named(const char *text) {
  struct name *n = names;
  while (n && strcmp(n->text, text)) n = n->next;
  return n;
}
// Tells one listener. The lock is held; blocks run later on their queue.
static void tell(struct listener *l) {
  if (l->held) { l->late = true; return; }
  if (l->handler) {
    int token = l->token; notify_handler_t handler = l->handler;
    dispatch_async(l->queue, ^{
      pthread_mutex_lock(&lock); bool wanted = with(token) != NULL; pthread_mutex_unlock(&lock);
      if (wanted) handler(token);
    });
  } else if (l->sig) {
    kill(getpid(), l->sig);
  } else if (l->out >= 0) {
    uint32_t number = htonl((uint32_t)l->token);
    (void)!write(l->out, &number, sizeof number);
  }
}
static uint32_t add(const char *text, int *token, struct listener with) {
  if (!text || !*text) return NOTIFY_STATUS_INVALID_NAME;
  struct listener *l = malloc(sizeof *l); if (!l) return NOTIFY_STATUS_FAILED;
  *l = with;
  pthread_mutex_lock(&lock);
  struct name *n = named(text);
  if (!n) {
    n = calloc(1, sizeof *n);
    if (n && !(n->text = strdup(text))) { free(n); n = NULL; }
    if (!n) { pthread_mutex_unlock(&lock); free(l); return NOTIFY_STATUS_FAILED; }
    n->next = names; names = n;
  }
  n->users++; l->name = n; l->seen = n->posts - 1;  // The first check always says yes.
  l->token = *token = ++last_token; l->next = listeners; listeners = l;
  pthread_mutex_unlock(&lock);
  return NOTIFY_STATUS_OK;
}

EXPORT uint32_t notify_post(const char *text) {
  if (!text || !*text) return NOTIFY_STATUS_INVALID_NAME;
  pthread_mutex_lock(&lock);
  struct name *n = named(text);
  if (n) {
    n->posts++;
    for (struct listener *l = listeners; l; l = l->next) if (l->name == n) tell(l);
  }
  pthread_mutex_unlock(&lock);
  return NOTIFY_STATUS_OK;
}
EXPORT uint32_t notify_register_check(const char *text, int *token) { return add(text, token, (struct listener){.in = -1, .out = -1}); }
EXPORT uint32_t notify_register_signal(const char *text, int sig, int *token) {
  return sig <= 0 || sig >= NSIG ? NOTIFY_STATUS_INVALID_SIGNAL : add(text, token, (struct listener){.in = -1, .out = -1, .sig = sig});
}
EXPORT uint32_t notify_register_dispatch(const char *text, int *token, dispatch_queue_t queue, notify_handler_t handler) {
  if (!queue || !handler) return NOTIFY_STATUS_FAILED;
  struct listener l = {.in = -1, .out = -1, .queue = queue, .handler = Block_copy(handler)};
  dispatch_retain(queue);
  uint32_t r = add(text, token, l);
  if (r) { dispatch_release(queue); Block_release(l.handler); }
  return r;
}
EXPORT uint32_t notify_register_file_descriptor(const char *text, int *fd, int flags, int *token) {
  struct listener l = {.in = -1, .out = -1};
  if (flags & NOTIFY_REUSE) {
    pthread_mutex_lock(&lock);
    struct listener *o = listeners; while (o && (o->in != *fd || o->out < 0)) o = o->next;
    if (o) { l.in = o->in; l.out = dup(o->out); l.shares = true; }
    pthread_mutex_unlock(&lock);
    if (l.out < 0) return NOTIFY_STATUS_INVALID_FILE;
  } else {
    int ends[2]; if (pipe(ends)) return NOTIFY_STATUS_FAILED;
    fcntl(ends[0], F_SETFD, FD_CLOEXEC); fcntl(ends[1], F_SETFD, FD_CLOEXEC); fcntl(ends[1], F_SETFL, O_NONBLOCK);
    l.in = ends[0]; l.out = ends[1];
  }
  uint32_t r = add(text, token, l);
  if (r) { close(l.out); if (!l.shares) close(l.in); } else *fd = l.in;
  return r;
}
EXPORT uint32_t notify_cancel(int token) {
  pthread_mutex_lock(&lock);
  struct listener **at = &listeners; while (*at && (*at)->token != token) at = &(*at)->next;
  struct listener *l = *at;
  bool last = true;  // Nobody else reads from this descriptor.
  if (l) {
    *at = l->next;
    for (struct listener *o = listeners; o; o = o->next) if (o->out >= 0 && o->in == l->in) last = false;
    if (!--l->name->users) {
      struct name **n = &names; while (*n != l->name) n = &(*n)->next;
      *n = l->name->next; free(l->name->text); free(l->name);
    }
  }
  pthread_mutex_unlock(&lock);
  if (!l) return NOTIFY_STATUS_INVALID_TOKEN;
  if (l->out >= 0) { close(l->out); if (last) close(l->in); }
  if (l->handler) {
    // After everything that is still on its way.
    dispatch_queue_t queue = l->queue; notify_handler_t handler = l->handler;
    dispatch_async(queue, ^{ Block_release(handler); }); dispatch_release(queue);
  }
  free(l);
  return NOTIFY_STATUS_OK;
}

#define WITH(token, ...) \
  pthread_mutex_lock(&lock); struct listener *l = with(token); if (l) { __VA_ARGS__; } pthread_mutex_unlock(&lock); \
  return l ? NOTIFY_STATUS_OK : NOTIFY_STATUS_INVALID_TOKEN
EXPORT uint32_t notify_check(int token, int *check) { *check = 0; WITH(token, *check = l->seen != l->name->posts; l->seen = l->name->posts); }
EXPORT uint32_t notify_suspend(int token) { WITH(token, l->held++); }
EXPORT uint32_t notify_resume(int token) { WITH(token, if (l->held && !--l->held && l->late) { l->late = false; tell(l); }); }
EXPORT uint32_t notify_set_state(int token, uint64_t state) { WITH(token, l->name->state = state); }
EXPORT uint32_t notify_get_state(int token, uint64_t *state) { WITH(token, *state = l->name->state); }
EXPORT bool notify_is_valid_token(int token) { pthread_mutex_lock(&lock); bool is = with(token); pthread_mutex_unlock(&lock); return is; }
