/* A shell in a terminal: it has to see the terminal, its size and what is
   typed, and Ctrl+C has to end a program in it, not the shell. */
#include <android/log.h>
#include <errno.h>
#include <jni.h>
#include <poll.h>
#include <pty.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static char seen[16384];
static size_t length;

/* Read until TEXT appears, for at most ten seconds. */
static int wait_for(int fd, const char *text) {
  for (int left = 100; left > 0; left--) {
    struct pollfd p = {fd, POLLIN, 0};
    if (strstr(seen, text)) return 1;
    if (poll(&p, 1, 100) <= 0) continue;
    ssize_t n = read(fd, seen + length, sizeof seen - 1 - length);
    if (n <= 0) return 0;
    seen[length += (size_t)n] = 0;
  }
  return 0;
}
static int type(int fd, const char *text) {
  length = 0;
  seen[0] = 0;
  return write(fd, text, strlen(text)) == (ssize_t)strlen(text);
}

static const char *check(void) {
  static char wrong[200];
  int fd, status;
  const struct winsize size = {.ws_row = 33, .ws_col = 77};
  const pid_t child = forkpty(&fd, NULL, NULL, &size);
  if (child < 0) {
    snprintf(wrong, sizeof wrong, "forkpty: %s", strerror(errno));
    return wrong;
  }
  if (!child) {
    execl("/system/bin/sh", "sh", (char *)NULL);
    _exit(127);
  }
  const char *result = NULL;
  /* The answers differ from what is typed, as the terminal shows that, too. */
  if (!type(fd, "echo is$((6*7)) $(tty)\n") || !wait_for(fd, "is42 /dev/pts/")) result = "no answer of the shell";
  else if (!type(fd, "echo size $(stty size) end\n") || !wait_for(fd, "size 33 77 end")) result = "wrong size";
  else if (!type(fd, "sleep 60; echo after$((1+1))\n") || usleep(500000) || write(fd, "\003", 1) != 1 ||
           write(fd, "echo still$((2+2))\n", 19) != 19 || !wait_for(fd, "still4") || strstr(seen, "after2")) result = "Ctrl+C";
  else if (!type(fd, "exit 5\n") || waitpid(child, &status, 0) != child || !WIFEXITED(status) || WEXITSTATUS(status) != 5) result = "wrong end";
  if (result) {
    __android_log_print(ANDROID_LOG_INFO, "TERMINAL", "last seen: %s", seen);
    kill(child, SIGKILL);
    waitpid(child, NULL, 0);
  }
  close(fd);
  return result;
}

JNIEXPORT jstring JNICALL Java_org_anyos_test_terminal_Main_run(JNIEnv *env, jclass type_) {
  const char *wrong = check();
  return wrong ? (*env)->NewStringUTF(env, wrong) : NULL;
}
