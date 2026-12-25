// libcups: printers for programs that do not use AppKit's. They see none; the
// printers of anyOS are in the window of NSPrintOperation.
#include <errno.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
typedef struct { char *name, *value; } Option;
enum { NOT_FOUND = 0x406, NO_SERVICE = 0x503 };
const char *cupsServer(void) { return "localhost"; }
int cupsLastError(void) { return NOT_FOUND; }
const char *cupsLastErrorString(void) { return "No printers"; }
int cupsGetDests(void **out) { *out = NULL; return 0; }
int cupsGetDests2(void *http, void **out) { *out = NULL; return 0; }
void cupsFreeDests(int n, void *d) {}
void *cupsGetNamedDest(void *http, const char *name, const char *instance) { return NULL; }
int cupsEnumDests(unsigned flags, int wait, int *cancel, unsigned type, unsigned mask, void *call, void *x) { return 1; }
int cupsCopyDest(void *d, int n, void **out) { return n; }
void *cupsCopyDestInfo(void *http, void *d) { return NULL; }
void cupsFreeDestInfo(void *i) {}
int cupsCheckDestSupported(void *http, void *d, void *i, const char *option, const char *value) { return 0; }
void *cupsConnectDest(void *d, unsigned flags, int wait, int *cancel, char *resource, size_t room, void *call, void *x) { return NULL; }
int cupsGetDestMediaCount(void *http, void *d, void *i, unsigned flags) { return 0; }
int cupsGetDestMediaByIndex(void *http, void *d, void *i, int n, unsigned flags, void *out) { return 0; }
int cupsGetDestMediaDefault(void *http, void *d, void *i, unsigned flags, void *out) { return 0; }
const char *cupsLocalizeDestMedia(void *http, void *d, void *i, unsigned flags, void *size) { return NULL; }
const char *cupsGetOption(const char *name, int n, const Option *o) { for (int i = 0; i < n; i++) if (!strcasecmp(o[i].name, name)) return o[i].value; return NULL; }
void *cupsDoRequest(void *http, void *request, const char *resource) { free(request); return NULL; }
void httpClose(void *h) {}
void *httpGetAddress(void *h) { return NULL; }
int httpAddrPort(void *a) { return 0; }
const char *httpGetHostname(void *h, char *out, int room) { if (!out || room < 1) return NULL; strlcpy(out, "localhost", (size_t)room); return out; }
int ippPort(void) { return 631; }
void *ippNew(void) { return calloc(1, 64); }
void *ippNewRequest(int op) { return ippNew(); }
void ippDelete(void *i) { free(i); }
void *ippAddString(void *i, int group, int tag, const char *name, const char *language, const char *value) { return NULL; }
void *ippAddStrings(void *i, int group, int tag, const char *name, int n, const char *language, const char *const *values) { return NULL; }
void *ippFindAttribute(void *i, const char *name, int type) { return NULL; }
int ippGetCount(void *a) { return 0; }
const char *ippGetString(void *a, int n, const char **language) { return NULL; }
// Descriptions of PostScript printers. There are none.
void *ppdOpenFile(const char *path) { return NULL; }
void *ppdOpenFd(int fd) { return NULL; }
void ppdClose(void *p) {}
void *ppdFindOption(void *p, const char *name) { return NULL; }
void *ppdFindMarkedChoice(void *p, const char *name) { return NULL; }
