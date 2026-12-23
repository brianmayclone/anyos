/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/types.h>
typedef __darwin_mach_port_t mach_port_t; typedef __uint32_t mach_port_name_t, mach_port_right_t, mach_port_type_t, mach_port_delta_u; typedef __uint64_t mach_port_context_t; typedef int mach_port_delta_t;
typedef struct mach_port_limits { __uint32_t mpl_qlimit; } mach_port_limits_t; typedef struct mach_port_options { __uint32_t flags; mach_port_limits_t mpl; __uint64_t reserved[2]; } mach_port_options_t;
#define MACH_PORT_NULL 0
#define MACH_PORT_DEAD (~0u)
#define MACH_PORT_VALID(n) ((n) != MACH_PORT_NULL && (n) != MACH_PORT_DEAD)
#define MACH_PORT_RIGHT_SEND 0u
#define MACH_PORT_RIGHT_RECEIVE 1u
#define MACH_PORT_RIGHT_SEND_ONCE 2u
#define MACH_PORT_RIGHT_PORT_SET 3u
#define MACH_PORT_RIGHT_DEAD_NAME 4u
#define MACH_PORT_TYPE_NONE 0u
#define MACH_PORT_TYPE_SEND 0x10000u
#define MACH_PORT_TYPE_RECEIVE 0x20000u
#define MACH_PORT_TYPE_PORT_SET 0x80000u
#define MACH_PORT_TYPE_DEAD_NAME 0x100000u
#define MACH_PORT_LIMITS_INFO 1
#define MACH_PORT_LIMITS_INFO_COUNT 1
#define MPO_CONTEXT_AS_GUARD 1
#define MPO_QLIMIT 2
#define MPO_INSERT_SEND_RIGHT 0x10
#define MPO_STRICT 0x20
