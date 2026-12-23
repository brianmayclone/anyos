/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stddef.h>
#include <sys/types.h>
#include <sys/_timespec.h>
#include <xlocale.h>
#define CLOCKS_PER_SEC ((clock_t)1000000)
#define TIME_UTC 1
struct tm { int tm_sec, tm_min, tm_hour, tm_mday, tm_mon, tm_year, tm_wday, tm_yday, tm_isdst; long tm_gmtoff; char *tm_zone; };
typedef enum {
  CLOCK_REALTIME = 0, CLOCK_MONOTONIC = 6, CLOCK_MONOTONIC_RAW = 4, CLOCK_MONOTONIC_RAW_APPROX = 5, CLOCK_UPTIME_RAW = 8,
  CLOCK_UPTIME_RAW_APPROX = 9, CLOCK_PROCESS_CPUTIME_ID = 12, CLOCK_THREAD_CPUTIME_ID = 16
} clockid_t;
#define CLOCK_REALTIME CLOCK_REALTIME
#define CLOCK_MONOTONIC CLOCK_MONOTONIC
#define CLOCK_MONOTONIC_RAW CLOCK_MONOTONIC_RAW
#define CLOCK_UPTIME_RAW CLOCK_UPTIME_RAW
#define CLOCK_PROCESS_CPUTIME_ID CLOCK_PROCESS_CPUTIME_ID
#define CLOCK_THREAD_CPUTIME_ID CLOCK_THREAD_CPUTIME_ID
__BEGIN_DECLS

char *asctime(const struct tm *); clock_t clock(void); char *ctime(const time_t *); double difftime(time_t, time_t);
struct tm *gmtime(const time_t *); struct tm *localtime(const time_t *); time_t mktime(struct tm *); size_t strftime(char *, size_t, const char *, const struct tm *);
time_t time(time_t *); char *strptime(const char *, const char *, struct tm *); time_t timegm(struct tm *); void tzset(void);
struct tm *gmtime_r(const time_t *, struct tm *); struct tm *localtime_r(const time_t *, struct tm *); char *ctime_r(const time_t *, char *);
char *asctime_r(const struct tm *, char *); int nanosleep(const struct timespec *, struct timespec *); int timespec_get(struct timespec *, int);
int clock_gettime(clockid_t, struct timespec *); int clock_getres(clockid_t, struct timespec *); __uint64_t clock_gettime_nsec_np(clockid_t);
extern char *tzname[]; extern long timezone; extern int daylight;
__END_DECLS
