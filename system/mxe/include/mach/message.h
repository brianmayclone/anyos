/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <mach/kern_return.h>
#include <mach/port.h>
typedef __uint32_t mach_msg_bits_t, mach_msg_size_t, mach_msg_timeout_t, mach_msg_type_name_t; typedef int mach_msg_id_t, mach_msg_option_t; typedef kern_return_t mach_msg_return_t;
typedef struct { mach_msg_bits_t msgh_bits; mach_msg_size_t msgh_size; mach_port_t msgh_remote_port, msgh_local_port; mach_port_name_t msgh_voucher_port; mach_msg_id_t msgh_id; } mach_msg_header_t;
typedef struct { mach_msg_size_t msgh_descriptor_count; } mach_msg_body_t; typedef struct { mach_msg_header_t header; mach_msg_body_t body; } mach_msg_base_t;
typedef struct { __uint32_t msgh_trailer_type, msgh_trailer_size; } mach_msg_trailer_t; typedef struct { __uint32_t val[8]; } audit_token_t;
typedef struct { __uint32_t msgh_trailer_type, msgh_trailer_size, msgh_seqno, msgh_sender[2]; audit_token_t msgh_audit; mach_port_name_t msgh_context[2]; int msgh_ad; mach_port_name_t msgh_labels; } mach_msg_max_trailer_t;
#pragma pack(push, 4)
typedef struct { mach_port_t name; mach_msg_size_t pad1; unsigned pad2 : 16, disposition : 8, type : 8; } mach_msg_port_descriptor_t;
typedef struct { void *address; unsigned deallocate : 8, copy : 8, pad1 : 8, type : 8; mach_msg_size_t size; } mach_msg_ool_descriptor_t;
#pragma pack(pop)
#define MACH_MSG_PORT_DESCRIPTOR 0
#define MACH_MSG_OOL_DESCRIPTOR 1
#define MAX_TRAILER_SIZE ((mach_msg_size_t)sizeof(mach_msg_max_trailer_t))
#define round_msg(x) (((mach_msg_size_t)(x) + 3) & ~3u)
#define MACH_MSG_TYPE_MOVE_RECEIVE 16
#define MACH_MSG_TYPE_MOVE_SEND 17
#define MACH_MSG_TYPE_MOVE_SEND_ONCE 18
#define MACH_MSG_TYPE_COPY_SEND 19
#define MACH_MSG_TYPE_MAKE_SEND 20
#define MACH_MSG_TYPE_MAKE_SEND_ONCE 21
#define MACH_MSGH_BITS(r, l) ((r) | (l) << 8)
#define MACH_MSGH_BITS_COMPLEX 0x80000000u
#define MACH_MSG_TIMEOUT_NONE 0
#define MACH_SEND_MSG 1
#define MACH_RCV_MSG 2
#define MACH_MSGH_BITS_REMOTE(b) ((b) & 0x1f)
#define MACH_MSGH_BITS_LOCAL(b) ((b) >> 8 & 0x1f)
#define MACH_RCV_LARGE 4
#define MACH_SEND_TIMEOUT 0x10
#define MACH_RCV_TIMEOUT 0x100
#define MACH_RCV_VOUCHER 0x800
#define MACH_MSG_TRAILER_FORMAT_0 0
#define MACH_RCV_TRAILER_AV 7
#define MACH_RCV_TRAILER_AUDIT 3
#define MACH_RCV_TRAILER_TYPE(x) (((x) & 0xf) << 28)
#define MACH_RCV_TRAILER_ELEMENTS(x) (((x) & 0xf) << 24)
#define MACH_MSG_SUCCESS 0
#define MACH_MSG_MASK 0x3e00
#define MACH_MSG_IPC_SPACE 0x2000
#define MACH_MSG_VM_SPACE 0x1000
#define MACH_MSG_IPC_KERNEL 0x800
#define MACH_MSG_VM_KERNEL 0x400
#define MACH_SEND_INVALID_DEST 0x10000003
#define MACH_SEND_TOO_LARGE 0x10000008
#define MACH_SEND_NO_BUFFER 0x1000000d
#define MACH_SEND_TIMED_OUT 0x10000004
#define MACH_RCV_TIMED_OUT 0x10004003
#define MACH_RCV_TOO_LARGE 0x10004004
#define MACH_RCV_HEADER_ERROR 0x1000400b
#define MACH_RCV_BODY_ERROR 0x1000400c
__BEGIN_DECLS
mach_msg_return_t mach_msg(mach_msg_header_t *, mach_msg_option_t, mach_msg_size_t, mach_msg_size_t, mach_port_name_t, mach_msg_timeout_t, mach_port_name_t); void mach_msg_destroy(mach_msg_header_t *);
__END_DECLS
