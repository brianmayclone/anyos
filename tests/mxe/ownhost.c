/* A confined program with the internet reaches listeners of the same program on
 * this computer, as Logseq needs for its database, and no others.
 *
 *   ownhost serve     another program that listens, until it is killed
 *   ownhost FOLDER    the test, while `ownhost serve` runs
 *   ownhost open FILE listens and opens a document, which starts this program as
 *                     Reach.app: it must not reach the one that opened it
 *   ownhost helper    started directly by `ownhost open`, as its helper
 *   ownhost rate      connections per second within this computer */
#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <unistd.h>
#define FOREIGN 47111
#define NOBODY 47112
#define OPENER 47113
#define RESULT "/Users/Shared/ownhost-opened.txt"
extern char **environ;
int sandbox_init_with_parameters(const char *, uint64_t, const char *const *, char **);
int sandbox_check(pid_t, const char *, int, ...);
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s (errno %d)\n", __LINE__, #x, errno); } } while (0)

typedef union { struct sockaddr any; struct sockaddr_in four; struct sockaddr_in6 six; } Address;
static socklen_t size(const Address *a) { return a->any.sa_family == AF_INET ? sizeof a->four : sizeof a->six; }
static Address at(const char *text, uint16_t port) {
  Address a; memset(&a, 0, sizeof a);
  if (strchr(text, ':')) { a.six.sin6_family = AF_INET6; a.six.sin6_port = htons(port); inet_pton(AF_INET6, text, &a.six.sin6_addr); }
  else { a.four.sin_family = AF_INET; a.four.sin_port = htons(port); inet_pton(AF_INET, text, &a.four.sin_addr); }
  return a;
}
static int listening(const char *text, uint16_t port, uint16_t *out) {
  Address a = at(text, port); int s = socket(a.any.sa_family, SOCK_STREAM, 0), on = 1; setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
  if (s < 0 || bind(s, &a.any, size(&a)) || listen(s, 8)) return -1;
  socklen_t n = sizeof a; if (out && !getsockname(s, &a.any, &n)) *out = ntohs(a.four.sin_port); return s;
}
/* 0, or why there is no connection. */
static int reach(const char *text, uint16_t port, int kind) {
  Address a = at(text, port); int s = socket(a.any.sa_family, kind, 0); if (s < 0) return errno;
  int e = connect(s, &a.any, size(&a)) ? errno : 0; char c = 0;
  if (!e && kind == SOCK_STREAM && (read(s, &c, 1) != 1 || c != 'o')) e = -1; // The own listener says "o".
  close(s); return e;
}
/* Closes after the other side: how a quick end is noticed is not the subject here. */
static void serve(int s, char c) { for (;;) { char end; int t = accept(s, NULL, NULL); if (t < 0) return; write(t, &c, 1); read(t, &end, 1); close(t); } }

static int confine(const char *folder) {
  char *error = NULL, id[16]; snprintf(id, sizeof id, "%d", getppid());
  const char *values[] = {"BUNDLE_PATH", folder, "BROWSER_PID", id, "NETWORK_SERVICE_STORAGE_PATHS_COUNT", "1", "NETWORK_SERVICE_STORAGE_PATH_0", folder, 0};
  // Rules that are not known are not applied, and only the second call tells.
  return sandbox_init_with_parameters("(version 1)(deny default)", 0, values, &error) || sandbox_check(getpid(), NULL, 0) != 1;
}
static int inside(const char *folder, uint16_t four, uint16_t six, int gone, int told) {
  char c;
  CHECK(reach("127.0.0.1", FOREIGN, SOCK_STREAM) == -1); // It is there, and says something else.
  CHECK(confine(folder) == 0);
  CHECK(reach("127.0.0.1", four, SOCK_STREAM) == 0); CHECK(reach("::ffff:127.0.0.1", four, SOCK_STREAM) == 0); CHECK(reach("::1", six, SOCK_STREAM) == 0);
  // Somebody else and nobody look the same.
  CHECK(reach("127.0.0.1", FOREIGN, SOCK_STREAM) == ENETUNREACH); CHECK(reach("127.0.0.1", NOBODY, SOCK_STREAM) == ENETUNREACH);
  CHECK(reach("::ffff:127.0.0.1", FOREIGN, SOCK_STREAM) == ENETUNREACH); CHECK(reach("::1", FOREIGN, SOCK_STREAM) == ENETUNREACH);
  CHECK(reach("127.0.0.2", four, SOCK_STREAM) == ENETUNREACH); CHECK(reach("0.0.0.0", four, SOCK_STREAM) == ENETUNREACH); CHECK(reach("::", six, SOCK_STREAM) == ENETUNREACH);
  CHECK(reach("127.0.0.1", four, SOCK_DGRAM) == ENETUNREACH); CHECK(reach("::1", six, SOCK_DGRAM) == ENETUNREACH);
  // The listener ends, and its port is as closed as any other.
  write(told, "x", 1); read(gone, &c, 1); CHECK(reach("127.0.0.1", four, SOCK_STREAM) == ENETUNREACH);
  printf("inside: %d checks, %d failures\n", checks, failures); fflush(stdout); return failures != 0;
}

/* Started on its own, from the desktop or a shell of another system, while somebody listens at OPENER. */
static int opened(void) {
  FILE *f = fopen(RESULT, "w"); CHECK(reach("127.0.0.1", OPENER, SOCK_STREAM) == -1); // It is there.
  mkdir("/Users/Shared/own2", 0700); CHECK(confine("/Users/Shared/own2") == 0); CHECK(reach("127.0.0.1", OPENER, SOCK_STREAM) == ENETUNREACH);
  printf("opened: %d checks, %d failures\n", checks, failures); if (f) { fprintf(f, "opened: %d checks, %d failures\n", checks, failures); fclose(f); } return failures != 0;
}
/* Started by the program that listens, with no `open` in between: it is a part of that one. */
static int helper(void) { mkdir("/Users/Shared/own4", 0700); int a = confine("/Users/Shared/own4"), b = reach("127.0.0.1", OPENER, SOCK_STREAM); return a || b != -1; }
static int opens(char *document) {
  unlink(RESULT); int s = listening("127.0.0.1", OPENER, NULL), status = -1; CHECK(s >= 0); fflush(stdout); pid_t server = fork(), tool = 0; if (!server) serve(s, 'f'); close(s);
  // The same connection from a process of this program is allowed.
  pid_t child = fork(); if (!child) { mkdir("/Users/Shared/own3", 0700); int a = confine("/Users/Shared/own3"), b = reach("127.0.0.1", OPENER, SOCK_STREAM); _exit(a || b != -1); }
  CHECK(waitpid(child, &status, 0) == child && status == 0);
  char *direct[] = {"/Applications/Reach.app/Contents/MacOS/Reach", "helper", NULL};
  CHECK(!posix_spawn(&tool, direct[0], NULL, NULL, direct, environ)); status = -1; CHECK(waitpid(tool, &status, 0) == tool && status == 0);
  if (*document) { char *words[] = {"/usr/bin/open", document, NULL}; CHECK(!posix_spawn(&tool, words[0], NULL, NULL, words, environ)); } else { printf("LISTENING\n"); fflush(stdout); }
  char line[100] = ""; for (int i = 0; i < 600 && !strchr(line, '\n'); i++) { usleep(200000); FILE *f = fopen(RESULT, "r"); if (f) { if (!fgets(line, sizeof line, f)) *line = 0; fclose(f); } }
  CHECK(strstr(line, "3 checks, 0 failures")); kill(server, SIGKILL); waitpid(server, NULL, 0);
  printf("opener: %d checks, %d failures, it wrote: %s\n", checks, failures, line); return failures != 0;
}
static double now(void) { struct timeval t; gettimeofday(&t, NULL); return (double)t.tv_sec + (double)t.tv_usec / 1e6; }
/* The kernel has 256 places, and a closed connection keeps its own for a moment: few at a time, then a pause. */
static int rate(void) {
  enum { TIMES = 60 }; uint16_t port = 0; int s = listening("127.0.0.1", 0, &port); fflush(stdout); pid_t server = fork(); if (!server) serve(s, 'o'); close(s);
  for (int round = 0; round < 12; round++) {
    double all = 0, longest = 0; int bad = 0, last = 0;
    for (int i = 0; i < TIMES; i++) { double a = now(); int e = reach("127.0.0.1", port, SOCK_STREAM); a = now() - a; all += a; if (a > longest) longest = a; if (e) { bad++; last = e; } }
    printf("rate: %.0f per second, longest %.1f ms, %d failed (%d)\n", TIMES / all, longest * 1000, bad, last); fflush(stdout); sleep(3);
  }
  kill(server, SIGKILL); waitpid(server, NULL, 0); printf("rate: done\n"); return 0;
}

int main(int argc, char **argv) {
  signal(SIGPIPE, SIG_IGN); uint16_t four = 0, six = 0; if (argc == 2 && !strcmp(argv[1], "helper")) return helper(); if (argc == 1 || strstr(argv[0], "/Reach")) return opened();
  if (!strcmp(argv[1], "open")) return opens(argc > 2 ? argv[2] : ""); if (!strcmp(argv[1], "rate")) return rate(); if (argc != 2) return 2;
  if (!strcmp(argv[1], "serve")) { int s = listening("127.0.0.1", FOREIGN, NULL); printf("LISTENING %d\n", s >= 0); fflush(stdout); serve(s, 'f'); return 1; }
  mkdir(argv[1], 0700); int a = listening("127.0.0.1", 0, &four), b = listening("::1", 0, &six); CHECK(a >= 0 && b >= 0);
  int gone[2], told[2]; CHECK(!pipe(gone) && !pipe(told)); fflush(stdout);
  pid_t first = fork(); if (!first) serve(a, 'o'); pid_t second = fork(); if (!second) { close(a); serve(b, 'o'); } close(b);
  pid_t child = fork(); if (!child) { close(a); _exit(inside(argv[1], four, six, gone[0], told[1])); }
  close(told[1]); char c; read(told[0], &c, 1); close(a); int status = -1; kill(first, SIGKILL); waitpid(first, NULL, 0); write(gone[1], "x", 1);
  CHECK(waitpid(child, &status, 0) == child && status == 0); kill(second, SIGKILL); waitpid(second, NULL, 0);
  printf("ownhost: %d checks, %d failures\n", checks, failures); return failures != 0;
}
