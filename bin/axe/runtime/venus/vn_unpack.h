/* SPDX-License-Identifier: MIT
 *
 * Textures of phones (ETC2, EAC and ASTC) on graphics cards that do not know
 * these formats. See vn_unpack.c.
 */
#ifndef VN_UNPACK_H
#define VN_UNPACK_H

#include "vn_common.h"

#include "vk_format.h"
#include "vk_texcompress_astc.h"
#include "vk_texcompress_etc2.h"

struct vn_command_buffer;
struct vn_command_pool;
struct vn_physical_device;

#define VN_UNPACK_ASTC_SIZES 14
#define VN_UNPACK_PUSHES 8

/* What the shaders get, declared again in both of them. */
struct vn_unpack_params {
   VkDeviceAddress src;
   VkDeviceAddress dst;
   VkDeviceAddress luts;
   uint32_t blocks[2];
   uint32_t src_row;   /* all in words of 32 bits */
   uint32_t src_slice;
   uint32_t dst_row;
   uint32_t dst_slice;
   uint32_t kind;
   uint32_t table;
};

/* The formats that the driver unpacks for a card. */
struct vn_unpack_support {
   bool etc2;
   bool astc;
};

/* Of a device: made when an app loads its first texture of a kind. */
struct vn_unpack {
   simple_mtx_t mutex;
   VkPipelineLayout layout;
   VkPipeline etc2;
   VkPipeline astc[VN_UNPACK_ASTC_SIZES];
   VkBuffer luts;
   VkDeviceMemory luts_memory;
   VkDeviceAddress luts_address;
   uint32_t tables[VN_UNPACK_ASTC_SIZES];
};

/* Of a command buffer: its memory, and what the app has set for its own
 * compute work, because unpacking must not change that.
 */
struct vn_unpack_cmd {
   struct list_head chunks;
   bool busy;
   VkPipeline pipeline;
   uint8_t values[sizeof(struct vn_unpack_params)];
   struct vn_unpack_push {
      VkPipelineLayout layout;
      VkShaderStageFlags stages;
      uint32_t offset;
      uint32_t size;
      uint32_t zero;   /* no gaps, pushes are compared as bytes */
   } pushes[VN_UNPACK_PUSHES];
   uint32_t push_count;
};

/* The format that an image of this format has on the card, or
 * VK_FORMAT_UNDEFINED if the card gets it as it is.
 */
static inline VkFormat
vn_unpack_format(const struct vn_unpack_support *support, VkFormat format)
{
   VkFormat plain = VK_FORMAT_UNDEFINED;
   if (support->etc2)
      plain = vk_texcompress_etc2_emulation_format(format);
   if (support->astc && plain == VK_FORMAT_UNDEFINED)
      plain = vk_texcompress_astc_emulation_format(format);
   return plain;
}

void
vn_unpack_init_physical_device(struct vn_physical_device *physical_dev);

void
vn_unpack_limit_format_features(VkFormatProperties2 *props);

bool
vn_unpack_image_supported(const VkPhysicalDeviceImageFormatInfo2 *info);

const VkDeviceCreateInfo *
vn_unpack_fix_device_info(const struct vn_physical_device *physical_dev,
                          const VkDeviceCreateInfo *info,
                          const VkAllocationCallbacks *alloc,
                          VkDeviceCreateInfo *local,
                          void **storage);

void
vn_unpack_init(struct vn_unpack *unpack);

void
vn_unpack_fini(struct vn_device *dev);

void
vn_unpack_copy_to_image(struct vn_command_buffer *cmd,
                        VkBuffer buffer,
                        VkImage image,
                        VkImageLayout layout,
                        uint32_t region_count,
                        const VkBufferImageCopy *regions);

void
vn_unpack_track_push(struct vn_unpack_cmd *state,
                     VkPipelineLayout layout,
                     VkShaderStageFlags stages,
                     uint32_t offset,
                     uint32_t size,
                     const void *values);

void
vn_unpack_cmd_reset(struct vn_command_buffer *cmd);

void
vn_unpack_pool_trim(struct vn_command_pool *pool);

#endif /* VN_UNPACK_H */
