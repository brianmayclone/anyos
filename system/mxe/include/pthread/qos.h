/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/_pthread_types.h>
#include <sys/cdefs.h>
#define QOS_MIN_RELATIVE_PRIORITY (-15)
#ifndef QOS_CLASS_USER_INTERACTIVE
#define QOS_CLASS_USER_INTERACTIVE 0x21
#define QOS_CLASS_USER_INITIATED 0x19
#define QOS_CLASS_DEFAULT 0x15
#define QOS_CLASS_UTILITY 0x11
#define QOS_CLASS_BACKGROUND 9
#define QOS_CLASS_UNSPECIFIED 0
#endif
typedef unsigned int qos_class_t; typedef struct pthread_override_s *pthread_override_t;
__BEGIN_DECLS
qos_class_t qos_class_self(void); qos_class_t qos_class_main(void); int pthread_set_qos_class_self_np(qos_class_t, int); int pthread_attr_set_qos_class_np(pthread_attr_t *, qos_class_t, int);
int pthread_get_qos_class_np(pthread_t, qos_class_t *, int *); pthread_override_t pthread_override_qos_class_start_np(pthread_t, qos_class_t, int); int pthread_override_qos_class_end_np(pthread_override_t);
__END_DECLS
