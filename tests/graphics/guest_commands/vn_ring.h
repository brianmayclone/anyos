/* Only named by functions that are not used here. */
#pragma once
#include "vn_cs.h"
#define VN_SUBMIT_LOCAL_CMD_SIZE 256
#define VN_TRACE_FUNC()
struct vn_ring;
struct vn_ring_submit_command { bool ring_seqno_valid; };
struct vn_cs_encoder *vn_ring_submit_command_init(struct vn_ring *, struct vn_ring_submit_command *, void *, size_t, size_t);
void vn_ring_submit_command(struct vn_ring *, struct vn_ring_submit_command *);
struct vn_cs_decoder *vn_ring_get_command_reply(struct vn_ring *, struct vn_ring_submit_command *);
void vn_ring_free_command_reply(struct vn_ring *, struct vn_ring_submit_command *);
