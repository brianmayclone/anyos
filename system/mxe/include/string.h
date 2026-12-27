/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stddef.h>
#include <sys/types.h>
#include <xlocale.h>
__BEGIN_DECLS

void *memchr(const void *, int, size_t); int memcmp(const void *, const void *, size_t); void *memcpy(void *, const void *, size_t);
void *memmove(void *, const void *, size_t); void *memset(void *, int, size_t); void *memccpy(void *, const void *, int, size_t);
void *memmem(const void *, size_t, const void *, size_t); void memset_pattern4(void *, const void *, size_t);
int memset_s(void *, size_t, int, size_t); void memset_pattern8(void *, const void *, size_t); void memset_pattern16(void *, const void *, size_t);
char *strcat(char *, const char *); char *strchr(const char *, int); int strcmp(const char *, const char *); int strcoll(const char *, const char *);
char *strcpy(char *, const char *); size_t strcspn(const char *, const char *); char *strerror(int); int strerror_r(int, char *, size_t);
size_t strlen(const char *); size_t strnlen(const char *, size_t); char *strncat(char *, const char *, size_t);
int strncmp(const char *, const char *, size_t); char *strncpy(char *, const char *, size_t); char *strpbrk(const char *, const char *);
char *strrchr(const char *, int); size_t strspn(const char *, const char *); char *strstr(const char *, const char *);
char *strtok(char *, const char *); char *strtok_r(char *, const char *, char **); size_t strxfrm(char *, const char *, size_t);
char *strdup(const char *); char *strndup(const char *, size_t); char *stpcpy(char *, const char *); char *stpncpy(char *, const char *, size_t);
size_t strlcat(char *, const char *, size_t); size_t strlcpy(char *, const char *, size_t); char *strnstr(const char *, const char *, size_t);
char *strsep(char **, const char *); char *strcasestr(const char *, const char *); char *strsignal(int);
int strcasecmp(const char *, const char *); int strncasecmp(const char *, const char *, size_t);
int bcmp(const void *, const void *, size_t); void bcopy(const void *, void *, size_t); void bzero(void *, size_t); int ffs(int);
__END_DECLS
