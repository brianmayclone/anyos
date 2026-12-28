// Rules for a process in two steps, as browsers use them: one process turns the
// text and its parameters into a block of bytes, another one applies it. The
// block holds the parameters here, as only these are understood, see
// `runtime/src/sys/confine.rs`.
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

int sandbox_init_with_parameters(const char *text, uint64_t flags, const char *const *parameters, char **error);

typedef struct { const char **list; size_t size, room; } Parameters;
typedef struct { char *builtin; unsigned char *bytes; size_t length; } Profile;
static const char MARK[8] = "MXErule";

static void explain(char **error, const char *text) { if (error) *error = strdup(text); }

Parameters *sandbox_create_params(void) { return calloc(1, sizeof(Parameters)); }
// Names and values in turn, with a null at the end.
int sandbox_set_param(Parameters *p, const char *name, const char *value) {
  if (p->size + 3 > p->room) {
    const size_t room = p->room ? p->room * 2 : 16;
    const char **more = realloc(p->list, room * sizeof *more); if (!more) return -1;
    p->list = more; p->room = room;
  }
  char *n = strdup(name), *v = strdup(value); if (!n || !v) { free(n); free(v); return -1; }
  p->list[p->size++] = n; p->list[p->size++] = v; p->list[p->size] = NULL;
  return 0;
}
void sandbox_free_params(Parameters *p) {
  if (!p) return;
  for (size_t i = 0; i < p->size; i++) free((char *)p->list[i]);
  free(p->list); free(p);
}
Profile *sandbox_compile_string(const char *text, Parameters *p, char **error) {
  if (error) *error = NULL;
  size_t n = sizeof MARK; for (size_t i = 0; p && i < p->size; i++) n += strlen(p->list[i]) + 1;
  Profile *o = calloc(1, sizeof *o); if (o) o->bytes = malloc(n);
  if (!o || !o->bytes) { free(o); explain(error, "out of memory"); return NULL; }
  o->length = n; unsigned char *at = o->bytes; memcpy(at, MARK, sizeof MARK); at += sizeof MARK;
  for (size_t i = 0; p && i < p->size; i++) { const size_t k = strlen(p->list[i]) + 1; memcpy(at, p->list[i], k); at += k; }
  return o;
}
void sandbox_free_profile(Profile *p) { if (p) { free(p->builtin); free(p->bytes); free(p); } }
int sandbox_apply(const Profile *p) {
  if (!p || p->length < sizeof MARK || memcmp(p->bytes, MARK, sizeof MARK) || (p->length > sizeof MARK && p->bytes[p->length - 1])) { errno = EINVAL; return -1; }
  size_t count = 0; for (size_t i = sizeof MARK; i < p->length; i++) count += !p->bytes[i];
  const char **list = calloc(count + 1, sizeof *list); if (!list) return -1;
  const char *at = (const char *)p->bytes + sizeof MARK; for (size_t i = 0; i < count; i++) { list[i] = at; at += strlen(at) + 1; }
  char *error = NULL; const int r = sandbox_init_with_parameters(NULL, 0, list, &error);
  free(error); free(list);
  return r;
}
