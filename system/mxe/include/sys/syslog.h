/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <stdarg.h>
#define LOG_EMERG 0
#define LOG_ALERT 1
#define LOG_CRIT 2
#define LOG_ERR 3
#define LOG_WARNING 4
#define LOG_NOTICE 5
#define LOG_INFO 6
#define LOG_DEBUG 7
#define LOG_USER 8
__BEGIN_DECLS

void openlog(const char *, int, int); void closelog(void); void syslog(int, const char *, ...) __printflike(2, 3); void vsyslog(int, const char *, va_list);
__END_DECLS
