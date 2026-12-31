// login: starts the shell of a user. Terminal emulators run it for each window, always for the user who runs them.
// It has no more rights than its caller. So it starts nothing for others, and without -f, which stands for
// "already signed in", it refuses instead of asking for a password that it could not check.
#include <errno.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int count, char **words) {
  int signed_in = 0, plain = 0, keep = 0, option;
  while ((option = getopt(count, words, "+fh:lpqs")) != -1) {
    if (option == 'f') signed_in = 1;
    else if (option == 'l') plain = 1; // not a new session: same folder, normal name of the shell
    else if (option == 'p') keep = 1;
    else if (option == '?') return fprintf(stderr, "Usage: login -f [-lpqs] [user [command [argument ...]]]\n"), 1;
  }
  words += optind;
  struct passwd *user = *words ? getpwnam(*words) : getpwuid(getuid());
  if (!user || user->pw_uid != getuid() || !signed_in) return fprintf(stderr, "Login incorrect\n"), 1;
  if (*words) words++;

  const char *shell = user->pw_shell && *user->pw_shell ? user->pw_shell : "/bin/sh", *terminal = getenv("TERM");
  if (!keep) {
    static char *none[] = {NULL};
    extern char **environ;
    char *kept = terminal ? strdup(terminal) : NULL;
    environ = none;
    if (kept) setenv("TERM", kept, 1);
    setenv("PATH", "/usr/bin:/bin:/usr/sbin:/sbin", 1);
  }
  setenv("HOME", user->pw_dir, !keep); setenv("SHELL", shell, !keep);
  setenv("USER", user->pw_name, 1); setenv("LOGNAME", user->pw_name, 1);
  if (!plain && chdir(user->pw_dir)) fprintf(stderr, "No home directory %s\n", user->pw_dir);

  if (*words) execvp(*words, words);
  else {
    const char *slash = strrchr(shell, '/');
    char name[256];
    snprintf(name, sizeof name, "%s%s", plain ? "" : "-", slash ? slash + 1 : shell);
    execl(shell, name, (char *)NULL);
  }
  int error = errno;
  fprintf(stderr, "login: %s: %s\n", *words ? *words : shell, strerror(error));
  return error == ENOENT ? 127 : 126;
}
