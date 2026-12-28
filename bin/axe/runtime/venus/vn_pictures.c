/* SPDX-License-Identifier: MIT */
#include "vn_pictures.h"

#include <sys/mman.h>
#include <sys/stat.h>
#include <vndk/hardware_buffer.h>

#include "venus-protocol/vn_protocol_driver_device_memory.h"
#include "vk_format.h"

#include "vn_android.h"
#include "vn_command_buffer.h"
#include "vn_device.h"
#include "vn_device_memory.h"
#include "vn_image.h"
#include "vn_physical_device.h"

#define VN_AHB_YV12 0x32315659

struct vn_picture {
   struct vn_shared_pixels shared;
   VkImageAspectFlags aspect;
   uint32_t layers;
   uint32_t region_count;
   VkBufferImageCopy regions[3];
   bool drawn;         /* the card can change it */
   bool acquired;      /* by a command recorded so far */
};

uint32_t
vn_pictures_memory_type(struct vn_device *dev, uint32_t allowed, VkMemoryPropertyFlags wanted)
{
   const VkPhysicalDeviceMemoryProperties *props = &dev->physical_device->memory_properties;
   for (uint32_t i = 0; i < props->memoryTypeCount; i++) {
      if ((allowed & (1u << i)) && (props->memoryTypes[i].propertyFlags & wanted) == wanted)
         return i;
   }
   return UINT32_MAX;
}

VkResult
vn_shared_pixels_init(struct vn_device *dev,
                      struct vn_shared_pixels *shared,
                      int fd,
                      size_t bytes,
                      VkBufferUsageFlags usage)
{
   const VkDevice device = vn_device_to_handle(dev);
   struct stat st;
   if (fstat(fd, &st) || !bytes || bytes > st.st_size)
      return VK_ERROR_INVALID_EXTERNAL_HANDLE;
   void *pixels = mmap(NULL, st.st_size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
   if (pixels == MAP_FAILED)
      return VK_ERROR_OUT_OF_HOST_MEMORY;
   shared->pixels = pixels;
   shared->mapped = st.st_size;
   shared->bytes = bytes;

   const VkBufferCreateInfo buffer_info = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
      .size = bytes,
      .usage = usage,
   };
   VkResult result = vn_CreateBuffer(device, &buffer_info, NULL, &shared->buffer);
   if (result != VK_SUCCESS)
      return result;

   const VkBufferMemoryRequirementsInfo2 req_info = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_MEMORY_REQUIREMENTS_INFO_2,
      .buffer = shared->buffer,
   };
   VkMemoryRequirements2 req = { .sType = VK_STRUCTURE_TYPE_MEMORY_REQUIREMENTS_2 };
   vn_GetBufferMemoryRequirements2(device, &req_info, &req);

   /* Reading memory that is not cached would take many times as long. */
   const VkMemoryPropertyFlags mapped =
      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
   const uint32_t allowed = req.memoryRequirements.memoryTypeBits;
   uint32_t type = vn_pictures_memory_type(dev, allowed, mapped | VK_MEMORY_PROPERTY_HOST_CACHED_BIT);
   if (type == UINT32_MAX)
      type = vn_pictures_memory_type(dev, allowed, mapped);
   if (type == UINT32_MAX)
      return VK_ERROR_OUT_OF_DEVICE_MEMORY;

   const VkMemoryAllocateInfo alloc_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
      .allocationSize = req.memoryRequirements.size,
      .memoryTypeIndex = type,
   };
   result = vn_AllocateMemory(device, &alloc_info, NULL, &shared->memory);
   if (result != VK_SUCCESS)
      return result;
   const VkBindBufferMemoryInfo bind = {
      .sType = VK_STRUCTURE_TYPE_BIND_BUFFER_MEMORY_INFO,
      .buffer = shared->buffer,
      .memory = shared->memory,
   };
   result = vn_BindBufferMemory2(device, 1, &bind);
   if (result != VK_SUCCESS)
      return result;
   const VkMemoryMapInfo map_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_MAP_INFO,
      .memory = shared->memory,
      .size = VK_WHOLE_SIZE,
   };
   return vn_MapMemory2(device, &map_info, &shared->copy);
}

void
vn_shared_pixels_fini(struct vn_device *dev, struct vn_shared_pixels *shared)
{
   const VkDevice device = vn_device_to_handle(dev);
   vn_DestroyBuffer(device, shared->buffer, NULL);
   vn_FreeMemory(device, shared->memory, NULL);
   if (shared->pixels)
      munmap(shared->pixels, shared->mapped);
   memset(shared, 0, sizeof(*shared));
}

bool
vn_picture_format_supported(VkFormat format)
{
   return format == VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM ||
          format == VK_FORMAT_G8_B8R8_2PLANE_420_UNORM ||
          (vk_format_is_color(format) && !vk_format_is_compressed(format) &&
           vk_format_get_plane_count(format) == 1);
}

/* Where the picture lies in the memory, as native/buffers.cpp of AXE lays it
 * out. Returns how much of the memory it takes, or 0 if it does not fit the image.
 */
static size_t
vn_picture_layout(struct vn_picture *picture,
                  const AHardwareBuffer_Desc *desc,
                  const VkImageCreateInfo *info)
{
   const uint32_t width = info->extent.width, height = info->extent.height;
   if (info->imageType != VK_IMAGE_TYPE_2D || info->mipLevels != 1 || width > desc->width ||
       height > desc->height || info->arrayLayers > desc->layers || desc->stride < desc->width)
      return 0;

   picture->aspect = VK_IMAGE_ASPECT_COLOR_BIT;
   picture->layers = info->arrayLayers;
   const size_t luma = (size_t)desc->stride * desc->height;
   const uint32_t chroma_rows = DIV_ROUND_UP(desc->height, 2);
   const VkExtent3D half = { DIV_ROUND_UP(width, 2), DIV_ROUND_UP(height, 2), 1 };
   VkBufferImageCopy *regions = picture->regions;
   regions[0] = (VkBufferImageCopy){
      .bufferRowLength = desc->stride,
      .bufferImageHeight = desc->height,
      .imageSubresource = { VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, info->arrayLayers },
      .imageExtent = { width, height, 1 },
   };
   picture->region_count = vk_format_get_plane_count(info->format);
   if (picture->region_count == 1)
      return luma * vk_format_get_blocksize(info->format) * desc->layers;

   if (info->arrayLayers != 1 ||
       desc->format != (picture->region_count == 3 ? VN_AHB_YV12 : AHARDWAREBUFFER_FORMAT_Y8Cb8Cr8_420))
      return 0;
   regions[0].imageSubresource.aspectMask = VK_IMAGE_ASPECT_PLANE_0_BIT;
   regions[1] = (VkBufferImageCopy){
      .bufferOffset = luma,
      .bufferRowLength = desc->stride / 2,
      .bufferImageHeight = chroma_rows,
      .imageSubresource = { VK_IMAGE_ASPECT_PLANE_1_BIT, 0, 0, 1 },
      .imageExtent = half,
   };
   const size_t chroma = (size_t)(desc->stride / 2) * chroma_rows;
   if (picture->region_count == 3) {
      /* Cr comes first. */
      regions[2] = regions[1];
      regions[2].imageSubresource.aspectMask = VK_IMAGE_ASPECT_PLANE_2_BIT;
      regions[1].bufferOffset += chroma;
   }
   return luma + 2 * chroma;
}

/* The memory of a buffer is the memory of the one image it is for. */
VkResult
vn_android_device_import_ahb(struct vn_device *dev,
                             struct vn_device_memory *mem,
                             const struct VkMemoryDedicatedAllocateInfo *dedicated_info)
{
   const VkDevice device = vn_device_to_handle(dev);
   const VkAllocationCallbacks *alloc = &dev->base.vk.alloc;
   struct vn_image *img = dedicated_info ? vn_image_from_handle(dedicated_info->image) : NULL;
   if (!img || !img->deferred_info || img->picture)
      return VK_ERROR_INVALID_EXTERNAL_HANDLE;

   VkImageCreateInfo info = img->deferred_info->create;
   const native_handle_t *handle = AHardwareBuffer_getNativeHandle(mem->base.vk.ahardware_buffer);
   AHardwareBuffer_Desc desc;
   AHardwareBuffer_describe(mem->base.vk.ahardware_buffer, &desc);
   if (!vn_picture_format_supported(info.format) || !handle || handle->numFds < 1)
      return VK_ERROR_INVALID_EXTERNAL_HANDLE;

   struct vn_picture *picture = vk_zalloc(alloc, sizeof(*picture), 8, VK_SYSTEM_ALLOCATION_SCOPE_OBJECT);
   if (!picture)
      return VK_ERROR_OUT_OF_HOST_MEMORY;
   img->picture = picture;
   picture->drawn = info.usage & (VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_STORAGE_BIT |
                                  VK_IMAGE_USAGE_TRANSFER_DST_BIT);
   VkBufferUsageFlags usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT;
   info.usage |= VK_IMAGE_USAGE_TRANSFER_DST_BIT;
   if (picture->drawn) {
      info.usage |= VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
      usage |= VK_BUFFER_USAGE_TRANSFER_DST_BIT;
   }
   info.tiling = VK_IMAGE_TILING_OPTIMAL;
   info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;

   const size_t bytes = vn_picture_layout(picture, &desc, &info);
   VkResult result = vn_shared_pixels_init(dev, &picture->shared, handle->data[0], bytes, usage);
   if (result == VK_SUCCESS && !img->deferred_info->initialized)
      result = vn_image_init_deferred(dev, &info, img);
   if (result != VK_SUCCESS)
      goto fail;

   const VkMemoryRequirements *req = &img->requirements[0].memory.memoryRequirements;
   uint32_t type = vn_pictures_memory_type(dev, req->memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
   if (type == UINT32_MAX)
      type = ffs(req->memoryTypeBits) - 1;
   const VkMemoryDedicatedAllocateInfo dedicated = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO,
      .image = dedicated_info->image,
   };
   const VkMemoryAllocateInfo memory_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
      .pNext = &dedicated,
      .allocationSize = req->size,
      .memoryTypeIndex = type,
   };
   VkDeviceMemory memory = vn_device_memory_to_handle(mem);
   result = vn_call_vkAllocateMemory(dev->primary_ring, device, &memory_info, NULL, &memory);
   if (result == VK_SUCCESS)
      return VK_SUCCESS;

fail:
   vn_picture_destroy(dev, img);
   return result;
}

void
vn_picture_destroy(struct vn_device *dev, struct vn_image *img)
{
   struct vn_picture *picture = img->picture;
   if (!picture)
      return;
   img->picture = NULL;
   vn_shared_pixels_fini(dev, &picture->shared);
   vk_free(&dev->base.vk.alloc, picture);
}

void
vn_picture_cmd_reset(struct vn_picture_cmd *state)
{
   util_dynarray_fini(&state->in);
   util_dynarray_fini(&state->out);
   state->busy = false;
}

void
vn_picture_cmd_merge(struct vn_picture_cmd *state, const struct vn_picture_cmd *secondary)
{
   util_dynarray_append_dynarray(&state->in, &secondary->in);
   util_dynarray_append_dynarray(&state->out, &secondary->out);
}

static bool
vn_picture_outside(uint32_t family)
{
   return family == VK_QUEUE_FAMILY_FOREIGN_EXT || family == VK_QUEUE_FAMILY_EXTERNAL;
}

/* The app takes the picture over. Some apps do not name the family for the
 * first use, then the undefined layout must not throw the picture away.
 */
static bool
vn_picture_comes(const struct vn_picture *picture, VkImageLayout old_layout, uint32_t src_family)
{
   return vn_picture_outside(src_family) ||
          (!picture->acquired && old_layout == VK_IMAGE_LAYOUT_UNDEFINED);
}

/* The app gives the picture away. Some apps only change the layout to the
 * general one after drawing.
 */
static bool
vn_picture_goes(const struct vn_picture *picture,
                VkImageLayout old_layout,
                VkImageLayout new_layout,
                uint32_t dst_family)
{
   return picture->drawn && (vn_picture_outside(dst_family) ||
                             (old_layout == VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL &&
                              new_layout == VK_IMAGE_LAYOUT_GENERAL));
}

static void
vn_picture_change_layout(VkCommandBuffer cmd,
                         const struct vn_image *img,
                         VkPipelineStageFlags src_stages,
                         VkPipelineStageFlags dst_stages,
                         VkAccessFlags src_access,
                         VkAccessFlags dst_access,
                         VkImageLayout old_layout,
                         VkImageLayout new_layout)
{
   const VkImageMemoryBarrier barrier = {
      .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
      .srcAccessMask = src_access,
      .dstAccessMask = dst_access,
      .oldLayout = old_layout,
      .newLayout = new_layout,
      .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .image = vn_image_to_handle((struct vn_image *)img),
      .subresourceRange = { img->picture->aspect, 0, 1, 0, img->picture->layers },
   };
   vn_CmdPipelineBarrier(cmd, src_stages, dst_stages, 0, 0, NULL, 0, NULL, 1, &barrier);
}

/* Leaves the image in the layout for transfers to it. */
static void
vn_picture_record_in(struct vn_command_buffer *cmd, struct vn_image *img)
{
   const VkCommandBuffer handle = vn_command_buffer_to_handle(cmd);
   struct vn_picture *picture = img->picture;
   vn_picture_change_layout(handle, img, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                            VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
                            VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
   vn_CmdCopyBufferToImage(handle, picture->shared.buffer, vn_image_to_handle(img),
                           VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, picture->region_count, picture->regions);
   picture->acquired = true;
   util_dynarray_append(&cmd->pictures.in, struct vn_image *, img);
}

/* Takes the image in the layout for transfers from it. */
static void
vn_picture_record_out(struct vn_command_buffer *cmd, struct vn_image *img, VkImageLayout new_layout)
{
   const VkCommandBuffer handle = vn_command_buffer_to_handle(cmd);
   struct vn_picture *picture = img->picture;
   vn_CmdCopyImageToBuffer(handle, vn_image_to_handle(img), VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                           picture->shared.buffer, picture->region_count, picture->regions);
   const VkBufferMemoryBarrier visible = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER,
      .srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
      .dstAccessMask = VK_ACCESS_HOST_READ_BIT,
      .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .buffer = picture->shared.buffer,
      .size = VK_WHOLE_SIZE,
   };
   vn_CmdPipelineBarrier(handle, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT,
                         0, 0, NULL, 1, &visible, 0, NULL);
   if (new_layout != VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL)
      vn_picture_change_layout(handle, img, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                               0, VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT,
                               VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, new_layout);
   util_dynarray_append(&cmd->pictures.out, struct vn_image *, img);
}

/* Both kinds of barriers have fields of the same names. */
#define VN_PICTURE_RECORD(cmd, images, count, local, src_stage, dst_stage, transfer, record)      \
   do {                                                                                           \
      (cmd)->pictures.busy = true;                                                                \
      for (uint32_t i = 0; i < (count); i++) {                                                    \
         struct vn_image *img = vn_image_from_handle((images)[i].image);                          \
         (local)[i] = (images)[i];                                                                \
         if (!img->picture)                                                                       \
            continue;                                                                             \
         if (vn_picture_comes(img->picture, (images)[i].oldLayout, (images)[i].srcQueueFamilyIndex)) { \
            vn_picture_record_in(cmd, img);                                                       \
            (local)[i].oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;                          \
            (local)[i].srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;                              \
            src_stage |= transfer;                                                                \
         }                                                                                        \
         if (vn_picture_goes(img->picture, (images)[i].oldLayout, (images)[i].newLayout,          \
                             (images)[i].dstQueueFamilyIndex)) {                                  \
            (local)[i].newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;                          \
            (local)[i].dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;                               \
            dst_stage |= transfer;                                                                \
         }                                                                                        \
         if (vn_picture_outside((images)[i].srcQueueFamilyIndex) ||                               \
             vn_picture_outside((images)[i].dstQueueFamilyIndex)) {                               \
            (local)[i].srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;                             \
            (local)[i].dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;                             \
         }                                                                                        \
      }                                                                                           \
      record;                                                                                     \
      for (uint32_t i = 0; i < (count); i++) {                                                    \
         struct vn_image *img = vn_image_from_handle((images)[i].image);                          \
         if (img->picture && vn_picture_goes(img->picture, (images)[i].oldLayout,                 \
                                             (images)[i].newLayout, (images)[i].dstQueueFamilyIndex)) \
            vn_picture_record_out(cmd, img, (images)[i].newLayout);                               \
      }                                                                                           \
      (cmd)->pictures.busy = false;                                                               \
   } while (0)

#define VN_PICTURE_ANY(cmd, images, count, any)                                                   \
   bool any = false;                                                                              \
   for (uint32_t i = 0; i < (count) && !(cmd)->pictures.busy && !(cmd)->builder.in_render_pass; i++) \
      any |= vn_image_from_handle((images)[i].image)->picture != NULL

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
                          const VkImageMemoryBarrier *images)
{
   VN_PICTURE_ANY(cmd, images, image_count, any);
   if (!any)
      return false;
   STACK_ARRAY(VkImageMemoryBarrier, local, image_count);
   VN_PICTURE_RECORD(cmd, images, image_count, local, src_stages, dst_stages, VK_PIPELINE_STAGE_TRANSFER_BIT,
                     vn_CmdPipelineBarrier(vn_command_buffer_to_handle(cmd), src_stages, dst_stages, flags,
                                           memory_count, memory, buffer_count, buffers, image_count, local));
   STACK_ARRAY_FINISH(local);
   return true;
}

bool
vn_picture_barrier(struct vn_command_buffer *cmd, const VkDependencyInfo *info)
{
   const VkImageMemoryBarrier2 *images = info->pImageMemoryBarriers;
   VN_PICTURE_ANY(cmd, images, info->imageMemoryBarrierCount, any);
   if (!any)
      return false;
   STACK_ARRAY(VkImageMemoryBarrier2, local, info->imageMemoryBarrierCount);
   VkDependencyInfo local_info = *info;
   local_info.pImageMemoryBarriers = local;
   VN_PICTURE_RECORD(cmd, images, info->imageMemoryBarrierCount, local, local[i].srcStageMask,
                     local[i].dstStageMask, VK_PIPELINE_STAGE_2_ALL_TRANSFER_BIT,
                     vn_CmdPipelineBarrier2(vn_command_buffer_to_handle(cmd), &local_info));
   STACK_ARRAY_FINISH(local);
   return true;
}

bool
vn_pictures_copy_in(const struct vn_command_buffer *cmd)
{
   util_dynarray_foreach(&cmd->pictures.in, struct vn_image *, img) {
      const struct vn_shared_pixels *shared = &(*img)->picture->shared;
      memcpy(shared->copy, shared->pixels, shared->bytes);
   }
   return cmd->pictures.out.size != 0;
}

void
vn_pictures_copy_out(const struct vn_command_buffer *cmd)
{
   util_dynarray_foreach(&cmd->pictures.out, struct vn_image *, img) {
      const struct vn_shared_pixels *shared = &(*img)->picture->shared;
      memcpy(shared->pixels, shared->copy, shared->bytes);
   }
}
