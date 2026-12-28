/* SPDX-License-Identifier: MIT
 *
 * Pictures that an Android app shares with other programs, decoders and
 * cameras (AHardwareBuffer).
 *
 * AXE keeps them in ordinary shared memory, which the graphics card does not
 * reach. An image for such a buffer therefore has memory of its own on the
 * card. The barrier that hands the picture to the card copies it there, and
 * the barrier that gives it back copies it out again.
 */
#ifndef VN_PICTURES_H
#define VN_PICTURES_H

#include "vn_common.h"

#include "util/u_dynarray.h"

struct vn_command_buffer;

/* Memory of AXE, and memory for its copy that the card and the processor reach. */
struct vn_shared_pixels {
   void *pixels;
   size_t mapped;
   size_t bytes;       /* that the picture takes */
   VkBuffer buffer;
   VkDeviceMemory memory;
   void *copy;
};

/* Of a command buffer: the images to copy before and after it runs. */
struct vn_picture_cmd {
   struct util_dynarray in;
   struct util_dynarray out;
   bool busy;          /* the driver itself records */
};

/* On failure the caller still calls vn_shared_pixels_fini(). */
VkResult
vn_shared_pixels_init(struct vn_device *dev,
                      struct vn_shared_pixels *shared,
                      int fd,
                      size_t bytes,
                      VkBufferUsageFlags usage);

void
vn_shared_pixels_fini(struct vn_device *dev, struct vn_shared_pixels *shared);

uint32_t
vn_pictures_memory_type(struct vn_device *dev, uint32_t allowed, VkMemoryPropertyFlags wanted);

/* An image for a buffer can have this format. */
bool
vn_picture_format_supported(VkFormat format);

void
vn_picture_destroy(struct vn_device *dev, struct vn_image *img);

void
vn_picture_cmd_reset(struct vn_picture_cmd *state);

void
vn_picture_cmd_merge(struct vn_picture_cmd *state, const struct vn_picture_cmd *secondary);

/* Record the barriers together with the copies that belong to them. False if
 * none of the images is such a picture, then nothing is recorded.
 */
bool
vn_picture_barrier(struct vn_command_buffer *cmd, const VkDependencyInfo *info);

bool
vn_picture_barrier_legacy(struct vn_command_buffer *cmd,
                          VkPipelineStageFlags src_stages,
                          VkPipelineStageFlags dst_stages,
                          VkDependencyFlags flags,
                          uint32_t memory_count,
                          const VkMemoryBarrier *memory,
                          uint32_t buffer_count,
                          const VkBufferMemoryBarrier *buffers,
                          uint32_t image_count,
                          const VkImageMemoryBarrier *images);

/* Before the card runs the commands. True if vn_pictures_copy_out() has to
 * follow when it is done.
 */
bool
vn_pictures_copy_in(const struct vn_command_buffer *cmd);

void
vn_pictures_copy_out(const struct vn_command_buffer *cmd);

#endif /* VN_PICTURES_H */
