// Reach a file of the user from native code of an app: 1 for each thing that works as it should.
#include <errno.h>
#include <fcntl.h>
#include <jni.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>

JNIEXPORT jint JNICALL Java_org_anyos_test_media_Main_paths(JNIEnv *e, jclass c, jstring s, jlong size) {
  const char *p = (*e)->GetStringUTFChars(e, s, 0);
  char head[16];
  struct stat st;
  int ok = 0, fd = open(p, O_RDONLY);
  FILE *f = fopen(p, "rb");
  ok |= (stat(p, &st) == 0 && st.st_size == size) << 0;
  ok |= (fd >= 0 && fstat(fd, &st) == 0 && st.st_size == size && read(fd, head, 16) == 16) << 1;
  ok |= (f && fread(head, 1, 16, f) == 16) << 2;
  ok |= (open(p, O_RDWR) < 0 && errno == EACCES) << 3;
  ok |= (access(p, R_OK) == 0 && access(p, W_OK) < 0) << 4;
  ok |= (unlink(p) < 0) << 5;
  if (f) fclose(f);
  if (fd >= 0) close(fd);
  return ok;
}
