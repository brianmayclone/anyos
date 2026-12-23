// What libcurl needs of MXE.
#include <dlfcn.h>
#include <pthread.h>
#include <string.h>
#include "roots.h"

static char path[1024];
static void find(void) {
  // The certificates lie next to the library, in the folder of MXE.
  static const char own[] = "usr/lib/libcurl.4.dylib", file[] = "private/etc/ssl/cert.pem"; Dl_info i; if (!dladdr((void *)find, &i) || !i.dli_fname) return;
  size_t n = strlen(i.dli_fname), k = sizeof own - 1; if (n < k || n - k + sizeof file > sizeof path || strcmp(i.dli_fname + n - k, own)) return; memcpy(path, i.dli_fname, n - k); memcpy(path + n - k, file, sizeof file);
}
// Without the file no server is trusted.
const char *mxe_roots(void) { static pthread_once_t once = PTHREAD_ONCE_INIT; pthread_once(&once, find); return path[0] ? path : "/nonexistent"; }
int Curl_macos_init(void) { return 0; }
