#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <jni.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

JNIEXPORT jint JNICALL Java_org_anyos_test_own_Main_calls(JNIEnv* e, jclass c, jstring folder) {
    char a[400], b[400], text[16] = "";
    const char* f = (*e)->GetStringUTFChars(e, folder, 0);
    snprintf(a, sizeof a, "%s/native.txt", f);
    snprintf(b, sizeof b, "%s/./../Own//native2.txt", f);
    struct stat s, t;
    int good = 0;
    FILE* file = fopen(a, "w");
    if (file) { fputs("native", file); fclose(file); }
    file = fopen(a, "a+");
    if (file) { fputs("!", file); rewind(file); fgets(text, sizeof text, file); fclose(file); }
    if (!strcmp(text, "native!")) good |= 1;
    int fd = openat(AT_FDCWD, a, O_RDWR | O_CLOEXEC);
    if (fd >= 0 && !fstat(fd, &s) && !stat(a, &t) && s.st_ino == t.st_ino && s.st_size == t.st_size && t.st_size == 7) good |= 2;
    if (fcntl(fd, F_GETFD) == FD_CLOEXEC && (fcntl(fd, F_GETFL) & O_ACCMODE) == O_RDWR) good |= 4;
    if (!rename(a, b) && access(a, F_OK) && errno == ENOENT && !access(b, R_OK | W_OK)) good |= 8;
    if (!truncate(b, 3) && !lstat(b, &s) && s.st_size == 3) good |= 16;
    if (open(b, O_CREAT | O_EXCL | O_WRONLY, 0600) < 0 && errno == EEXIST) good |= 32;
    if (!fstatat(AT_FDCWD, b, &s, 0) && !unlinkat(AT_FDCWD, b, 0) && stat(b, &s) && errno == ENOENT) good |= 64;
    if (fd >= 0) close(fd);
    (*e)->ReleaseStringUTFChars(e, folder, f);
    return good;
}
