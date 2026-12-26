// The launcher connects containers, as neither side may say who it is. An app
// asks it for a way to the shared services. They get each app with its name
// and its package.
#include "partner.h"

#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#include <string>

namespace {
int number(const char *name) {
  const char *value = getenv(name);
  if (!value) return -1;
  const int fd = atoi(value);
  fcntl(fd, F_SETFD, FD_CLOEXEC);  // not for further processes
  return fd;
}

// One message with exactly `count` files. The length of its text, or -1.
ssize_t receive(int from, char *text, size_t size, int *files, int count) {
  alignas(cmsghdr) char control[CMSG_SPACE(sizeof(int) * 4)];
  iovec part{text, size};
  msghdr h{};
  h.msg_iov = &part;
  h.msg_iovlen = 1;
  h.msg_control = control;
  h.msg_controllen = sizeof control;
  ssize_t n;
  while ((n = recvmsg(from, &h, MSG_CMSG_CLOEXEC)) < 0 && errno == EINTR) {}
  int had = 0, all[4];
  for (cmsghdr *c = n > 0 ? CMSG_FIRSTHDR(&h) : nullptr; c; c = CMSG_NXTHDR(&h, c)) {
    if (c->cmsg_level != SOL_SOCKET || c->cmsg_type != SCM_RIGHTS) continue;
    const int more = (c->cmsg_len - CMSG_LEN(0)) / sizeof(int);
    for (int i = 0; i < more && had < 4; i++) memcpy(&all[had++], CMSG_DATA(c) + i * sizeof(int), sizeof(int));
  }
  if (n > 0 && had == count) { if (count) memcpy(files, all, sizeof(int) * count); return n; }
  for (int i = 0; i < had; i++) close(all[i]);
  return -1;
}

int helper() {
  static const int fd = number("AXE_PARTNER_FD");
  return fd;
}

jint partner_ask(JNIEnv *, jclass) {
  char answer;
  int socket;
  if (helper() < 0 || send(helper(), "?", 1, MSG_NOSIGNAL) != 1) return -1;
  return receive(helper(), &answer, 1, &socket, 1) == 1 ? socket : -1;
}

// Ask the desktop for a window of the services.
jboolean partner_window(JNIEnv *, jclass) {
  char answer;
  return helper() >= 0 && send(helper(), "W", 1, MSG_NOSIGNAL) == 1 && receive(helper(), &answer, 1, nullptr, 0) == 1 && answer == '+';
}

// The next app: its name, and the connection and the package as files.
jobjectArray partner_accept(JNIEnv *e, jclass) {
  static const int gate = number("AXE_GATE_FD");
  while (gate >= 0) {
    const int from = accept4(gate, nullptr, nullptr, SOCK_CLOEXEC);
    if (from < 0) { if (errno == EINTR || errno == ECONNABORTED) continue; break; }
    char name[256];
    int files[2];
    const ssize_t n = receive(from, name, sizeof name - 1, files, 2);
    close(from);
    if (n < 0) continue;
    name[n] = 0;
    jobjectArray out = e->NewObjectArray(2, e->FindClass("java/lang/Object"), nullptr);
    jintArray list = e->NewIntArray(2);
    e->SetIntArrayRegion(list, 0, 2, files);
    e->SetObjectArrayElement(out, 0, e->NewStringUTF(name));
    e->SetObjectArrayElement(out, 1, list);
    return out;
  }
  return nullptr;
}
void partner_close(JNIEnv *, jclass, jint fd) { close(fd); }
}  // namespace

void axe_partner_register(JNIEnv *e, jclass host) {
  const JNINativeMethod methods[] = {
      {"partner", "()I", (void *)partner_ask},
      {"partnerWindow", "()Z", (void *)partner_window},
      {"accept", "()[Ljava/lang/Object;", (void *)partner_accept},
      {"close", "(I)V", (void *)partner_close},
  };
  e->RegisterNatives(host, methods, sizeof methods / sizeof *methods);
}
