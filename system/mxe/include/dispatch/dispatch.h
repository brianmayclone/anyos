/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>
#include <time.h>
#include <pthread/qos.h>
#if defined(__OBJC__) && !defined(DISPATCH_PLAIN)
#include <objc/NSObject.h>
@protocol OS_dispatch_object <NSObject>
@end
@protocol OS_dispatch_queue <OS_dispatch_object>
@end
typedef NSObject<OS_dispatch_queue> *dispatch_queue_t;
@protocol OS_dispatch_queue_attr <OS_dispatch_object>
@end
typedef NSObject<OS_dispatch_queue_attr> *dispatch_queue_attr_t;
@protocol OS_dispatch_group <OS_dispatch_object>
@end
typedef NSObject<OS_dispatch_group> *dispatch_group_t;
@protocol OS_dispatch_semaphore <OS_dispatch_object>
@end
typedef NSObject<OS_dispatch_semaphore> *dispatch_semaphore_t;
@protocol OS_dispatch_source <OS_dispatch_object>
@end
typedef NSObject<OS_dispatch_source> *dispatch_source_t;
@protocol OS_dispatch_data <OS_dispatch_object>
@end
typedef NSObject<OS_dispatch_data> *dispatch_data_t;
@protocol OS_dispatch_io <OS_dispatch_object>
@end
typedef NSObject<OS_dispatch_io> *dispatch_io_t;
typedef NSObject<OS_dispatch_object> *dispatch_object_t;
#define DISPATCH_GLOBAL(type, name) ((__bridge type)(void *)&(name))
#else
typedef struct dispatch_queue_s *dispatch_queue_t;
typedef struct dispatch_queue_attr_s *dispatch_queue_attr_t;
typedef struct dispatch_group_s *dispatch_group_t;
typedef struct dispatch_semaphore_s *dispatch_semaphore_t;
typedef struct dispatch_source_s *dispatch_source_t;
typedef struct dispatch_data_s *dispatch_data_t;
typedef struct dispatch_io_s *dispatch_io_t;
#ifdef __cplusplus
typedef void *dispatch_object_t;
#else
typedef union { dispatch_queue_t _queue; dispatch_queue_attr_t _queue_attr; dispatch_group_t _group; dispatch_semaphore_t _semaphore; dispatch_source_t _source; dispatch_data_t _data; dispatch_io_t _io; } dispatch_object_t __attribute__((__transparent_union__));
#endif
#define DISPATCH_GLOBAL(type, name) (&(name))
#endif
typedef const struct dispatch_source_type_s *dispatch_source_type_t;

typedef void (*dispatch_function_t)(void *); typedef uint64_t dispatch_time_t; typedef long dispatch_once_t; typedef unsigned int dispatch_qos_class_t, qos_class_t;
typedef unsigned long dispatch_block_flags_t, dispatch_io_type_t, dispatch_io_close_flags_t, dispatch_autorelease_frequency_t; typedef int dispatch_fd_t;
typedef void (^dispatch_block_t)(void);
typedef bool (^dispatch_data_applier_t)(dispatch_data_t, size_t, const void *, size_t); typedef void (^dispatch_io_handler_t)(bool, dispatch_data_t, int);
__BEGIN_DECLS
extern struct dispatch_queue_s _dispatch_main_q; extern struct dispatch_queue_attr_s _dispatch_queue_attr_concurrent; extern struct dispatch_data_s _dispatch_data_empty;
void dispatch_retain(dispatch_object_t); void dispatch_release(dispatch_object_t); void dispatch_set_context(dispatch_object_t, void *); void *dispatch_get_context(dispatch_object_t);
void dispatch_set_finalizer_f(dispatch_object_t, dispatch_function_t); void dispatch_set_target_queue(dispatch_object_t, dispatch_queue_t);
void dispatch_suspend(dispatch_object_t); void dispatch_resume(dispatch_object_t); void dispatch_activate(dispatch_object_t);
dispatch_queue_t dispatch_get_global_queue(long, unsigned long); dispatch_queue_t dispatch_get_current_queue(void);
dispatch_queue_t dispatch_queue_create(const char *, dispatch_queue_attr_t); dispatch_queue_t dispatch_queue_create_with_target(const char *, dispatch_queue_attr_t, dispatch_queue_t) __asm("_dispatch_queue_create_with_target$V2");
dispatch_queue_attr_t dispatch_queue_attr_make_with_qos_class(dispatch_queue_attr_t, dispatch_qos_class_t, int); dispatch_queue_attr_t dispatch_queue_attr_make_initially_inactive(dispatch_queue_attr_t);
dispatch_queue_attr_t dispatch_queue_attr_make_with_autorelease_frequency(dispatch_queue_attr_t, dispatch_autorelease_frequency_t);
dispatch_queue_t dispatch_workloop_create(const char *); dispatch_queue_t dispatch_workloop_create_inactive(const char *);
const char *dispatch_queue_get_label(dispatch_queue_t); dispatch_qos_class_t dispatch_queue_get_qos_class(dispatch_queue_t, int *);
void dispatch_queue_set_specific(dispatch_queue_t, const void *, void *, dispatch_function_t); void *dispatch_queue_get_specific(dispatch_queue_t, const void *); void *dispatch_get_specific(const void *);
void dispatch_assert_queue(dispatch_queue_t) __asm("_dispatch_assert_queue$V2"); void dispatch_assert_queue_not(dispatch_queue_t) __asm("_dispatch_assert_queue_not$V2"); void dispatch_assert_queue_barrier(dispatch_queue_t);
void dispatch_async(dispatch_queue_t, dispatch_block_t); void dispatch_async_f(dispatch_queue_t, void *, dispatch_function_t);
void dispatch_sync(dispatch_queue_t, dispatch_block_t); void dispatch_sync_f(dispatch_queue_t, void *, dispatch_function_t);
void dispatch_async_and_wait(dispatch_queue_t, dispatch_block_t); void dispatch_async_and_wait_f(dispatch_queue_t, void *, dispatch_function_t);
void dispatch_barrier_async(dispatch_queue_t, dispatch_block_t); void dispatch_barrier_async_f(dispatch_queue_t, void *, dispatch_function_t);
void dispatch_barrier_sync(dispatch_queue_t, dispatch_block_t); void dispatch_barrier_sync_f(dispatch_queue_t, void *, dispatch_function_t);
void dispatch_apply(size_t, dispatch_queue_t, void (^)(size_t)); void dispatch_apply_f(size_t, dispatch_queue_t, void *, void (*)(void *, size_t));
void dispatch_after(dispatch_time_t, dispatch_queue_t, dispatch_block_t); void dispatch_after_f(dispatch_time_t, dispatch_queue_t, void *, dispatch_function_t);
void dispatch_main(void) __dead2; dispatch_time_t dispatch_time(dispatch_time_t, int64_t); dispatch_time_t dispatch_walltime(const struct timespec *, int64_t);
void dispatch_once(dispatch_once_t *, dispatch_block_t); void dispatch_once_f(dispatch_once_t *, void *, dispatch_function_t);
dispatch_group_t dispatch_group_create(void); void dispatch_group_enter(dispatch_group_t); void dispatch_group_leave(dispatch_group_t); long dispatch_group_wait(dispatch_group_t, dispatch_time_t);
void dispatch_group_async(dispatch_group_t, dispatch_queue_t, dispatch_block_t); void dispatch_group_async_f(dispatch_group_t, dispatch_queue_t, void *, dispatch_function_t);
void dispatch_group_notify(dispatch_group_t, dispatch_queue_t, dispatch_block_t); void dispatch_group_notify_f(dispatch_group_t, dispatch_queue_t, void *, dispatch_function_t);
dispatch_semaphore_t dispatch_semaphore_create(long); long dispatch_semaphore_wait(dispatch_semaphore_t, dispatch_time_t); long dispatch_semaphore_signal(dispatch_semaphore_t);
dispatch_block_t dispatch_block_create(dispatch_block_flags_t, dispatch_block_t); dispatch_block_t dispatch_block_create_with_qos_class(dispatch_block_flags_t, dispatch_qos_class_t, int, dispatch_block_t);
void dispatch_block_perform(dispatch_block_flags_t, dispatch_block_t); void dispatch_block_cancel(dispatch_block_t); long dispatch_block_testcancel(dispatch_block_t);
long dispatch_block_wait(dispatch_block_t, dispatch_time_t); void dispatch_block_notify(dispatch_block_t, dispatch_queue_t, dispatch_block_t);
dispatch_source_t dispatch_source_create(dispatch_source_type_t, uintptr_t, unsigned long, dispatch_queue_t); void dispatch_source_cancel(dispatch_source_t); long dispatch_source_testcancel(dispatch_source_t);
void dispatch_source_set_event_handler(dispatch_source_t, dispatch_block_t); void dispatch_source_set_event_handler_f(dispatch_source_t, dispatch_function_t);
void dispatch_source_set_cancel_handler(dispatch_source_t, dispatch_block_t); void dispatch_source_set_cancel_handler_f(dispatch_source_t, dispatch_function_t);
void dispatch_source_set_registration_handler(dispatch_source_t, dispatch_block_t); void dispatch_source_set_registration_handler_f(dispatch_source_t, dispatch_function_t);
uintptr_t dispatch_source_get_handle(dispatch_source_t); unsigned long dispatch_source_get_mask(dispatch_source_t); unsigned long dispatch_source_get_data(dispatch_source_t);
void dispatch_source_merge_data(dispatch_source_t, unsigned long); void dispatch_source_set_timer(dispatch_source_t, dispatch_time_t, uint64_t, uint64_t);
dispatch_data_t dispatch_data_create(const void *, size_t, dispatch_queue_t, dispatch_block_t); size_t dispatch_data_get_size(dispatch_data_t); dispatch_data_t dispatch_data_create_map(dispatch_data_t, const void **, size_t *);
dispatch_data_t dispatch_data_create_concat(dispatch_data_t, dispatch_data_t); dispatch_data_t dispatch_data_create_subrange(dispatch_data_t, size_t, size_t); bool dispatch_data_apply(dispatch_data_t, dispatch_data_applier_t);
dispatch_data_t dispatch_data_copy_region(dispatch_data_t, size_t, size_t *);
dispatch_io_t dispatch_io_create(dispatch_io_type_t, dispatch_fd_t, dispatch_queue_t, void (^)(int)); dispatch_io_t dispatch_io_create_with_io(dispatch_io_type_t, dispatch_io_t, dispatch_queue_t, void (^)(int));
dispatch_io_t dispatch_io_create_with_path(dispatch_io_type_t, const char *, int, mode_t, dispatch_queue_t, void (^)(int));
void dispatch_io_read(dispatch_io_t, off_t, size_t, dispatch_queue_t, dispatch_io_handler_t); void dispatch_io_write(dispatch_io_t, off_t, dispatch_data_t, dispatch_queue_t, dispatch_io_handler_t);
void dispatch_io_close(dispatch_io_t, dispatch_io_close_flags_t); void dispatch_io_barrier(dispatch_io_t, dispatch_block_t); dispatch_fd_t dispatch_io_get_descriptor(dispatch_io_t);
void dispatch_io_set_high_water(dispatch_io_t, size_t); void dispatch_io_set_low_water(dispatch_io_t, size_t); void dispatch_io_set_interval(dispatch_io_t, uint64_t, unsigned long);
void dispatch_read(dispatch_fd_t, size_t, dispatch_queue_t, void (^)(dispatch_data_t, int)); void dispatch_write(dispatch_fd_t, dispatch_data_t, dispatch_queue_t, void (^)(dispatch_data_t, int));
/* For the run loop: runs what waits on the main queue, and tells when there is something. */
void _dispatch_main_queue_callback_4CF(void *); void _mxe_dispatch_set_main_waker(void (*)(void));
extern const struct dispatch_source_type_s _dispatch_source_type_data_add, _dispatch_source_type_data_or, _dispatch_source_type_data_replace, _dispatch_source_type_mach_send, _dispatch_source_type_mach_recv, _dispatch_source_type_memorypressure, _dispatch_source_type_proc, _dispatch_source_type_read, _dispatch_source_type_signal, _dispatch_source_type_timer, _dispatch_source_type_vnode, _dispatch_source_type_write;
extern const dispatch_block_t _dispatch_data_destructor_free, _dispatch_data_destructor_munmap;
__END_DECLS
#define dispatch_get_main_queue() DISPATCH_GLOBAL(dispatch_queue_t, _dispatch_main_q)
#define DISPATCH_QUEUE_SERIAL NULL
#define DISPATCH_QUEUE_CONCURRENT DISPATCH_GLOBAL(dispatch_queue_attr_t, _dispatch_queue_attr_concurrent)
#define DISPATCH_TARGET_QUEUE_DEFAULT NULL
#define DISPATCH_APPLY_AUTO NULL
#define DISPATCH_CURRENT_QUEUE_LABEL NULL
#define DISPATCH_QUEUE_PRIORITY_HIGH 2
#define DISPATCH_QUEUE_PRIORITY_DEFAULT 0
#define DISPATCH_QUEUE_PRIORITY_LOW (-2)
#define DISPATCH_QUEUE_PRIORITY_BACKGROUND INT16_MIN
#define QOS_CLASS_USER_INTERACTIVE 0x21
#define QOS_CLASS_USER_INITIATED 0x19
#define QOS_CLASS_DEFAULT 0x15
#define QOS_CLASS_UTILITY 0x11
#define QOS_CLASS_BACKGROUND 9
#define QOS_CLASS_UNSPECIFIED 0
#define DISPATCH_TIME_NOW 0ull
#define DISPATCH_TIME_FOREVER (~0ull)
#define NSEC_PER_SEC 1000000000ull
#define NSEC_PER_MSEC 1000000ull
#define NSEC_PER_USEC 1000ull
#define USEC_PER_SEC 1000000ull
#define DISPATCH_IO_STREAM 0
#define DISPATCH_IO_RANDOM 1
#define DISPATCH_IO_STOP 1
#define DISPATCH_BLOCK_BARRIER 1
#define DISPATCH_PROC_EXIT 0x80000000
#define DISPATCH_DATA_DESTRUCTOR_DEFAULT NULL
#define DISPATCH_DATA_DESTRUCTOR_FREE _dispatch_data_destructor_free
#define DISPATCH_DATA_DESTRUCTOR_MUNMAP _dispatch_data_destructor_munmap
#define dispatch_data_empty DISPATCH_GLOBAL(dispatch_data_t, _dispatch_data_empty)
#define DISPATCH_SOURCE_TYPE_DATA_ADD (&_dispatch_source_type_data_add)
#define DISPATCH_SOURCE_TYPE_DATA_OR (&_dispatch_source_type_data_or)
#define DISPATCH_SOURCE_TYPE_DATA_REPLACE (&_dispatch_source_type_data_replace)
#define DISPATCH_SOURCE_TYPE_MACH_SEND (&_dispatch_source_type_mach_send)
#define DISPATCH_SOURCE_TYPE_MACH_RECV (&_dispatch_source_type_mach_recv)
#define DISPATCH_SOURCE_TYPE_MEMORYPRESSURE (&_dispatch_source_type_memorypressure)
#define DISPATCH_SOURCE_TYPE_PROC (&_dispatch_source_type_proc)
#define DISPATCH_SOURCE_TYPE_READ (&_dispatch_source_type_read)
#define DISPATCH_SOURCE_TYPE_SIGNAL (&_dispatch_source_type_signal)
#define DISPATCH_SOURCE_TYPE_TIMER (&_dispatch_source_type_timer)
#define DISPATCH_SOURCE_TYPE_VNODE (&_dispatch_source_type_vnode)
#define DISPATCH_SOURCE_TYPE_WRITE (&_dispatch_source_type_write)
