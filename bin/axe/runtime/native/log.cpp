#include "services.h"

#include <android/log.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

// The log goes to where stderr was at the start. Many apps replace stderr by a
// pipe and log what comes out of it, which must not end up in the pipe again.
static int log_file = -1;
static void write_log(const struct __android_log_message *m) {
  char time_text[24], line[4096];
  const time_t seconds = time(nullptr);
  struct tm parts;
  localtime_r(&seconds, &parts);
  strftime(time_text, sizeof time_text, "%m-%d %H:%M:%S", &parts);
  const int level = m->priority >= 0 && m->priority <= ANDROID_LOG_SILENT ? m->priority : 0;
  const char *text = m->message ? m->message : "";
  do {
    const int length = strcspn(text, "\n");
    int n = snprintf(line, sizeof line, "%s %c %s %5d %5d %.*s", m->tag ? m->tag : "", "??VDIWEFS"[level], time_text,
                     getpid(), gettid(), length, text);
    if (n >= (int)sizeof line) n = sizeof line - 1;
    line[n++] = '\n';
    (void)!write(log_file, line, n);
    text += length;
  } while (*text++);
}
void keep_log() {
  log_file = fcntl(STDERR_FILENO, F_DUPFD_CLOEXEC, 100);
  if (log_file >= 0) __android_log_set_logger(write_log);
  // The runtime was started with the lowest level. Apps and the framework ask
  // before they collect details, such as the time of each database command.
  __android_log_set_minimum_priority(ANDROID_LOG_DEFAULT);
}
