/* SPDX-License-Identifier: MIT
 * What each graphics driver adds to desktop.c: copies from the computer's memory
 * to the picture that the desktop is on. */
#pragma once
#include <linux/types.h>
struct drm_gem_object;

/* Places are bytes from the start of the two buffers. */
struct card_copy {
	u64 from, to;
	u32 from_pitch, to_pitch, bytes, rows;
};
/* Both buffers stay where they are until card_copy_stop, which waits for the
 * card. *state is the driver's own. 0 or a negative error. */
int card_copy_start(struct drm_gem_object *picture, struct drm_gem_object *source, void **state);
int card_copy(void *state, const struct card_copy *);
int card_copy_stop(void *state);
#define CARD_COPY_WAIT HZ /* longer means that it hangs */

struct drm_client_buffer;
void desktop_copies(struct drm_client_buffer *); /* desktop.c */
