/* SPDX-License-Identifier: MIT
 * Conversion between pixel formats is left out. Planes with a copy in memory
 * still carry the state of such a conversion, it stays empty. */
#pragma once
struct drm_format_conv_state { char unused; };
static inline void drm_format_conv_state_init(struct drm_format_conv_state *state) {}
static inline void drm_format_conv_state_copy(struct drm_format_conv_state *state,
    const struct drm_format_conv_state *old) {}
static inline void drm_format_conv_state_release(struct drm_format_conv_state *state) {}
