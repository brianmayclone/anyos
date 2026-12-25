// SPDX-License-Identifier: MIT
// Stable sd-bus ABI used by the Debian session helper. The Linux build
// host needs the runtime library, but not the systemd development package.
#pragma once
#include <stddef.h>
#include <stdint.h>
#if __has_include(<systemd/sd-bus.h>)
#include <systemd/sd-bus.h>
#else
typedef struct sd_bus sd_bus;
typedef struct sd_bus_slot sd_bus_slot;
typedef struct sd_bus_message sd_bus_message;
typedef struct sd_bus_error sd_bus_error;
typedef struct sd_bus_creds sd_bus_creds;
typedef int (*sd_bus_message_handler_t)(sd_bus_message *, void *, sd_bus_error *);
#define SD_BUS_CREDS_UNIQUE_NAME (1ULL << 31)
int sd_bus_open_user(sd_bus **);
int sd_bus_get_fd(sd_bus *);
int sd_bus_get_events(sd_bus *);
int sd_bus_get_timeout(sd_bus *, uint64_t *);
int sd_bus_message_new_method_return(sd_bus_message *, sd_bus_message **);
int sd_bus_message_open_container(sd_bus_message *, char, const char *);
int sd_bus_message_close_container(sd_bus_message *);
int sd_bus_message_append(sd_bus_message *, const char *, ...);
sd_bus_message *sd_bus_message_unref(sd_bus_message *);
int sd_bus_send(sd_bus *, sd_bus_message *, uint64_t *);
int sd_bus_process(sd_bus *, sd_bus_message **);
int sd_bus_request_name(sd_bus *, const char *, uint64_t);
int sd_bus_get_name_creds(sd_bus *, const char *, uint64_t, sd_bus_creds **);
int sd_bus_creds_get_unique_name(sd_bus_creds *, const char **);
sd_bus_creds *sd_bus_creds_unref(sd_bus_creds *);
int sd_bus_object_path_is_valid(const char *);
int sd_bus_service_name_is_valid(const char *);
int sd_bus_add_match(sd_bus *, sd_bus_slot **, const char *, sd_bus_message_handler_t, void *);
int sd_bus_add_object(sd_bus *, sd_bus_slot **, const char *, sd_bus_message_handler_t, void *);
int sd_bus_add_fallback(sd_bus *, sd_bus_slot **, const char *, sd_bus_message_handler_t, void *);
int sd_bus_message_append_array(sd_bus_message *, char, const void *, size_t);
int sd_bus_message_skip(sd_bus_message *, const char *);
int sd_bus_message_at_end(sd_bus_message *, int);
int sd_bus_wait(sd_bus *, uint64_t);
int sd_bus_call_method_async(sd_bus *, sd_bus_slot **, const char *, const char *,
                            const char *, const char *, sd_bus_message_handler_t, void *, const char *, ...);
sd_bus_slot *sd_bus_slot_unref(sd_bus_slot *);
int sd_bus_emit_signal(sd_bus *, const char *, const char *, const char *, const char *, ...);
int sd_bus_reply_method_return(sd_bus_message *, const char *, ...);
int sd_bus_reply_method_errorf(sd_bus_message *, const char *, const char *, ...);
const char *sd_bus_message_get_sender(sd_bus_message *);
const char *sd_bus_message_get_path(sd_bus_message *);
int sd_bus_message_is_signal(sd_bus_message *, const char *, const char *);
int sd_bus_message_is_method_call(sd_bus_message *, const char *, const char *);
int sd_bus_message_read(sd_bus_message *, const char *, ...);
int sd_bus_message_enter_container(sd_bus_message *, char, const char *);
int sd_bus_message_exit_container(sd_bus_message *);
int sd_bus_message_is_method_error(sd_bus_message *, const char *);
sd_bus *sd_bus_message_get_bus(sd_bus_message *);
int sd_bus_call_method(sd_bus *, const char *, const char *, const char *, const char *,
                       sd_bus_error *, sd_bus_message **, const char *, ...);
int sd_bus_flush(sd_bus *);
int sd_bus_release_name(sd_bus *, const char *);
int sd_bus_message_has_signature(sd_bus_message *, const char *);
int sd_bus_message_read_array(sd_bus_message *, char, const void **, size_t *);
#endif
