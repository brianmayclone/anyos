/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#include <sys/cdefs.h>
#include <sys/types.h>
typedef off_t regoff_t;
typedef struct { int re_magic; size_t re_nsub; const char *re_endp; struct re_guts *re_g; } regex_t;
typedef struct { regoff_t rm_so, rm_eo; } regmatch_t;
#define REG_BASIC 0
#define REG_EXTENDED 1
#define REG_ICASE 2
#define REG_NOSUB 4
#define REG_NEWLINE 8
#define REG_NOSPEC 16
#define REG_LITERAL REG_NOSPEC
#define REG_PEND 32
#define REG_NOTBOL 1
#define REG_NOTEOL 2
#define REG_STARTEND 4
enum { REG_NOMATCH = 1, REG_BADPAT, REG_ECOLLATE, REG_ECTYPE, REG_EESCAPE, REG_ESUBREG, REG_EBRACK, REG_EPAREN, REG_EBRACE, REG_BADBR, REG_ERANGE, REG_ESPACE, REG_BADRPT, REG_EMPTY, REG_ASSERT, REG_INVARG, REG_ILLSEQ };
__BEGIN_DECLS
int regcomp(regex_t *__restrict, const char *__restrict, int);
int regexec(const regex_t *__restrict, const char *__restrict, size_t, regmatch_t *__restrict, int);
size_t regerror(int, const regex_t *__restrict, char *__restrict, size_t);
void regfree(regex_t *);
__END_DECLS
