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
// There is no server to talk to either, so requests stay empty and answers never come.
enum { HTTP_ERROR = -1 };
void *httpConnect2(const char *host, int port, void *addresses, int family, int encrypted, int block, int wait, int *cancel) { errno = ECONNREFUSED; return NULL; }
const char *cupsUser(void) { const char *u = getenv("USER"); return u ? u : "anonymous"; }
const char *cupsUserAgent(void) { return "CUPS/2.3.4"; }
int cupsSendRequest(void *http, void *request, const char *resource, size_t n) { return HTTP_ERROR; }
int cupsWriteRequestData(void *http, const char *b, size_t n) { return HTTP_ERROR; }
void *cupsGetResponse(void *http, const char *resource) { return NULL; }
int cupsCancelJob2(void *http, const char *name, int job, int purge) { return NOT_FOUND; }
void *cupsGetDest(const char *name, const char *instance, int n, void *all) { return NULL; }
void *cupsFindDestSupported(void *http, void *d, void *i, const char *option) { return NULL; }
void *cupsFindDestDefault(void *http, void *d, void *i, const char *option) { return NULL; }
const char *cupsLocalizeDestValue(void *http, void *d, void *i, const char *option, const char *value) { return NULL; }
const char *cupsGetPPD(const char *name) { return NULL; }
int cupsMarkOptions(void *p, int n, const Option *o) { return 0; }
void ppdMarkDefaults(void *p) {}
void *ppdFindAttr(void *p, const char *name, const char *spec) { return NULL; }
void *pwgMediaForSize(int width, int length) { return NULL; }
int ippSetVersion(void *i, int major, int minor) { return i != NULL; }
int ippGetStatusCode(void *i) { return NO_SERVICE; }
int ippValidateAttributes(void *i) { return 1; }
void *ippFirstAttribute(void *i) { return NULL; }
void *ippNextAttribute(void *i) { return NULL; }
const char *ippGetName(void *a) { return NULL; }
int ippGetInteger(void *a, int n) { return 0; }
int ippGetBoolean(void *a, int n) { return 0; }
int ippGetGroupTag(void *a) { return 0; }
int ippGetValueTag(void *a) { return 0; }
int ippGetRange(void *a, int n, int *upper) { if (upper) *upper = 0; return 0; }
int ippGetResolution(void *a, int n, int *y, int *units) { if (y) *y = 0; if (units) *units = 0; return 0; }
void *ippGetCollection(void *a, int n) { return NULL; }
void *ippAddInteger(void *i, int group, int tag, const char *name, int value) { return NULL; }
void *ippAddBoolean(void *i, int group, const char *name, char value) { return NULL; }
void *ippAddRange(void *i, int group, const char *name, int lower, int upper) { return NULL; }
void *ippAddCollection(void *i, int group, const char *name, void *value) { return NULL; }
void *ippAddCollections(void *i, int group, const char *name, int n, const void **values) { return NULL; }
void *ippCopyAttribute(void *to, void *a, int quick) { return NULL; }
void ippDeleteAttribute(void *i, void *a) {}
