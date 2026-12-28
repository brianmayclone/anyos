/* Part of the macOS interface that MXE provides. Written from the public documentation. */
#ifndef MXE_NOTIFY_H
#define MXE_NOTIFY_H
#include <sys/cdefs.h>
#include <stdbool.h>
#include <stdint.h>
#include <mach/message.h>
#include <dispatch/dispatch.h>
enum { NOTIFY_STATUS_OK, NOTIFY_STATUS_INVALID_NAME, NOTIFY_STATUS_INVALID_TOKEN, NOTIFY_STATUS_INVALID_PORT, NOTIFY_STATUS_INVALID_FILE, NOTIFY_STATUS_INVALID_SIGNAL,
       NOTIFY_STATUS_INVALID_REQUEST, NOTIFY_STATUS_NOT_AUTHORIZED, NOTIFY_STATUS_FAILED = 1000000 };
#define NOTIFY_REUSE 1
#define NOTIFY_TOKEN_INVALID -1
typedef void (^notify_handler_t)(int token);
__BEGIN_DECLS
uint32_t notify_post(const char *name);
uint32_t notify_register_dispatch(const char *name, int *token, dispatch_queue_t queue, notify_handler_t handler);
uint32_t notify_register_check(const char *name, int *token);
uint32_t notify_register_signal(const char *name, int sig, int *token);
uint32_t notify_register_file_descriptor(const char *name, int *fd, int flags, int *token);
uint32_t notify_check(int token, int *check);
uint32_t notify_cancel(int token);
uint32_t notify_suspend(int token);
uint32_t notify_resume(int token);
uint32_t notify_set_state(int token, uint64_t state);
uint32_t notify_get_state(int token, uint64_t *state);
bool notify_is_valid_token(int token);
__END_DECLS
#endif
