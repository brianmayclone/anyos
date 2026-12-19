// Access the AXE process's private, non-executable RAM volume. No other
// filesystem writes are needed. Never persist or log the credential or
// the cleartext test entry. A second process must see an empty profile.
#include <asm/unistd.h>
#include <linux/fcntl.h>
#define PROFILE "/data/user/0/com.beemdevelopment.aegis/"
#define STORE PROFILE "files/axe-synthetic"
static jbyteArray store_encrypted(JNIEnv *e, jbyteArray source) {
  if (syscall(__NR_mkdirat, AT_FDCWD, PROFILE "files", 0700) != 0)
    return NULL;
  jsize n = (*e)->GetArrayLength(e, source);
  if (n < 1 || n > 16384)
    return NULL;
  jbyte buf[16384];
  (*e)->GetByteArrayRegion(e, source, 0, n, buf);
  if ((*e)->ExceptionCheck(e))
    return NULL;
  int f = syscall(__NR_openat, AT_FDCWD, STORE ".part",
                  O_CREAT | O_TRUNC | O_WRONLY | O_CLOEXEC, 0600);
  if (f < 0)
    return NULL;
  int ok = write(f, buf, n) == n && fsync(f) == 0;
  if (close(f) || !ok)
    return NULL;
  if (syscall(__NR_renameat, AT_FDCWD, STORE ".part", AT_FDCWD, STORE) != 0)
    return NULL;
  f = syscall(__NR_openat, AT_FDCWD, STORE, O_RDONLY | O_CLOEXEC);
  if (f < 0)
    return NULL;
  __builtin_memset(buf, 0, sizeof buf);
  jbyte end;
  ok = read(f, buf, n) == n && read(f, &end, 1) == 0;
  if (close(f) || !ok)
    return NULL;
  jbyteArray bytes = (*e)->NewByteArray(e, n);
  if (!bytes)
    return NULL;
  (*e)->SetByteArrayRegion(e, bytes, 0, n, buf);
  if ((*e)->ExceptionCheck(e))
    return NULL;
  const char done[] = "AXE_PROFILE_OK private RAM\n";
  write(1, done, sizeof done - 1);
  return bytes;
}
#undef PROFILE
#undef STORE
