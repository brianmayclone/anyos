/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stdarg.h>
#include <stddef.h>
#include <sys/types.h>
typedef struct __sFILE FILE; typedef __int64_t fpos_t;
#define BUFSIZ 1024
#define EOF (-1)
#define FILENAME_MAX 1024
#define FOPEN_MAX 20
#define L_tmpnam 1024
#define TMP_MAX 308915776
#define P_tmpdir "/var/tmp/"
#define _IOFBF 0
#define _IOLBF 1
#define _IONBF 2
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#define stdin __stdinp
#define stdout __stdoutp
#define stderr __stderrp
__BEGIN_DECLS

extern FILE *__stdinp, *__stdoutp, *__stderrp;
void clearerr(FILE *); int fclose(FILE *); int feof(FILE *); int ferror(FILE *); int fflush(FILE *); int fgetc(FILE *);
int fgetpos(FILE *, fpos_t *); char *fgets(char *, int, FILE *); FILE *fopen(const char *, const char *);
int fprintf(FILE *, const char *, ...) __printflike(2, 3); int fputc(int, FILE *); int fputs(const char *, FILE *);
size_t fread(void *, size_t, size_t, FILE *); FILE *freopen(const char *, const char *, FILE *);
int fscanf(FILE *, const char *, ...) __scanflike(2, 3); int fseek(FILE *, long, int); int fsetpos(FILE *, const fpos_t *); long ftell(FILE *);
size_t fwrite(const void *, size_t, size_t, FILE *); int getc(FILE *); int getchar(void); void perror(const char *);
int printf(const char *, ...) __printflike(1, 2); int putc(int, FILE *); int putchar(int); int puts(const char *);
int remove(const char *); int rename(const char *, const char *); int renameat(int, const char *, int, const char *); void rewind(FILE *);
int scanf(const char *, ...) __scanflike(1, 2); void setbuf(FILE *, char *); int setvbuf(FILE *, char *, int, size_t);
int sprintf(char *, const char *, ...) __printflike(2, 3); int snprintf(char *, size_t, const char *, ...) __printflike(3, 4);
int sscanf(const char *, const char *, ...) __scanflike(2, 3); FILE *tmpfile(void); char *tmpnam(char *); int ungetc(int, FILE *);
int vfprintf(FILE *, const char *, va_list); int vprintf(const char *, va_list); int vsprintf(char *, const char *, va_list);
int vsnprintf(char *, size_t, const char *, va_list); int vfscanf(FILE *, const char *, va_list); int vscanf(const char *, va_list);
int vsscanf(const char *, const char *, va_list); int asprintf(char **, const char *, ...) __printflike(2, 3);
int vasprintf(char **, const char *, va_list); int dprintf(int, const char *, ...) __printflike(2, 3); int vdprintf(int, const char *, va_list);
FILE *fdopen(int, const char *); int fileno(FILE *); FILE *popen(const char *, const char *); int pclose(FILE *);
int fseeko(FILE *, off_t, int); off_t ftello(FILE *); void flockfile(FILE *); int ftrylockfile(FILE *); void funlockfile(FILE *);
int getc_unlocked(FILE *); int getchar_unlocked(void); int putc_unlocked(int, FILE *); int putchar_unlocked(int);
ssize_t getline(char **, size_t *, FILE *); ssize_t getdelim(char **, size_t *, int, FILE *); FILE *open_memstream(char **, size_t *);
FILE *fmemopen(void *, size_t, const char *);
__END_DECLS
