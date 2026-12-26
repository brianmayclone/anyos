/* SPDX-License-Identifier: MIT
 *
 * Windows of Android apps on Venus, in place of Mesa's vn_android.c.
 *
 * The memory of a window belongs to AXE and is ordinary shared memory, the
 * graphics card cannot draw into it. So an app draws into an image on the
 * card. vn_QueueSignalReleaseImageANDROID() lets the card copy the finished
 * picture into memory that the processor sees, and copies it to the window.
 * This function is the only place that does so.
 */
#include "vn_android.h"

#include <hardware/hwvulkan.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <vndk/hardware_buffer.h>
#include <vulkan/vk_icd.h>

#include "vk_android.h"
#include "vk_format.h"

#include "vn_command_buffer.h"
#include "vn_device.h"
#include "vn_device_memory.h"
#include "vn_image.h"
#include "vn_instance.h"
#include "vn_physical_device.h"
#include "vn_queue.h"

/* The picture of one window image on its way to the screen. */
struct vn_android_window {
   void *pixels;       /* the window's memory */
   size_t mapped;
   size_t bytes;       /* of the picture */
   uint32_t row;       /* in pixels */
   VkExtent3D extent;

   VkBuffer buffer;    /* what the card copies into */
   VkDeviceMemory memory;
   void *copy;

   uint32_t family;
   VkCommandPool pool;
   VkCommandBuffer cmd;
   VkFence fence;
};

static int
vn_hal_open(const struct hw_module_t *mod, const char *id, struct hw_device_t **dev);

static_assert(HWVULKAN_DISPATCH_MAGIC == ICD_LOADER_MAGIC, "");

PUBLIC struct hwvulkan_module_t HAL_MODULE_INFO_SYM = {
   .common = {
      .tag = HARDWARE_MODULE_TAG,
      .module_api_version = HWVULKAN_MODULE_API_VERSION_0_1,
      .hal_api_version = HARDWARE_HAL_API_VERSION,
      .id = HWVULKAN_HARDWARE_MODULE_ID,
      .name = "Venus for AXE",
      .author = "anyOS",
      .methods = &(hw_module_methods_t) { .open = vn_hal_open },
   },
};

static int
vn_hal_close(UNUSED struct hw_device_t *dev)
{
   return 0;
}

static hwvulkan_device_t vn_hal_dev = {
   .common = {
      .tag = HARDWARE_DEVICE_TAG,
      .version = HWVULKAN_DEVICE_API_VERSION_0_1,
      .module = &HAL_MODULE_INFO_SYM.common,
      .close = vn_hal_close,
   },
   .EnumerateInstanceExtensionProperties = vn_EnumerateInstanceExtensionProperties,
   .CreateInstance = vn_CreateInstance,
   .GetInstanceProcAddr = vn_GetInstanceProcAddr,
};

static int
vn_hal_open(UNUSED const struct hw_module_t *mod, UNUSED const char *id, struct hw_device_t **dev)
{
   *dev = &vn_hal_dev.common;
   return 0;
}

VkResult
vn_GetSwapchainGrallocUsage2ANDROID(UNUSED VkDevice device,
                                    UNUSED VkFormat format,
                                    UNUSED VkImageUsageFlags imageUsage,
                                    UNUSED VkSwapchainImageUsageFlagsANDROID swapchainImageUsage,
                                    uint64_t *grallocConsumerUsage,
                                    uint64_t *grallocProducerUsage)
{
   *grallocConsumerUsage = 0;
   *grallocProducerUsage = AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN;
   vn_tls_set_async_pipeline_create();
   return VK_SUCCESS;
}

void
vn_android_window_destroy(struct vn_device *dev, struct vn_image *img)
{
   struct vn_android_window *w = img->wsi.window;
   if (!w)
      return;
   const VkDevice device = vn_device_to_handle(dev);
   img->wsi.window = NULL;
   vn_DestroyFence(device, w->fence, NULL);
   vn_DestroyCommandPool(device, w->pool, NULL);
   vn_DestroyBuffer(device, w->buffer, NULL);
   vn_FreeMemory(device, w->memory, NULL);
   if (w->pixels)
      munmap(w->pixels, w->mapped);
   vk_free(&dev->base.vk.alloc, w);
}

static uint32_t
vn_android_memory_type(struct vn_device *dev, uint32_t allowed, VkMemoryPropertyFlags wanted)
{
   const VkPhysicalDeviceMemoryProperties *props = &dev->physical_device->memory_properties;
   for (uint32_t i = 0; i < props->memoryTypeCount; i++) {
      if ((allowed & (1u << i)) && (props->memoryTypes[i].propertyFlags & wanted) == wanted)
         return i;
   }
   return UINT32_MAX;
}

/* Memory for the copy that both the card and the processor reach. */
static VkResult
vn_android_window_init(struct vn_device *dev,
                       struct vn_android_window *w,
                       const VkImageCreateInfo *create_info,
                       const VkNativeBufferANDROID *anb)
{
   const VkDevice device = vn_device_to_handle(dev);
   const native_handle_t *handle = anb->handle;
   struct stat st;
   if (handle->numFds < 1 || fstat(handle->data[0], &st))
      return VK_ERROR_INVALID_EXTERNAL_HANDLE;

   w->extent = create_info->extent;
   w->row = anb->stride;
   w->bytes = (size_t)anb->stride * create_info->extent.height *
              vk_format_get_blocksize(create_info->format);
   w->mapped = st.st_size;
   if (!w->bytes || w->row < w->extent.width || w->bytes > w->mapped)
      return VK_ERROR_INVALID_EXTERNAL_HANDLE;
   void *pixels = mmap(NULL, w->mapped, PROT_READ | PROT_WRITE, MAP_SHARED, handle->data[0], 0);
   if (pixels == MAP_FAILED)
      return VK_ERROR_OUT_OF_HOST_MEMORY;
   w->pixels = pixels;

   const VkBufferCreateInfo buffer_info = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
      .size = w->bytes,
      .usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT,
   };
   VkResult result = vn_CreateBuffer(device, &buffer_info, NULL, &w->buffer);
   if (result != VK_SUCCESS)
      return result;

   const VkBufferMemoryRequirementsInfo2 req_info = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_MEMORY_REQUIREMENTS_INFO_2,
      .buffer = w->buffer,
   };
   VkMemoryRequirements2 req = { .sType = VK_STRUCTURE_TYPE_MEMORY_REQUIREMENTS_2 };
   vn_GetBufferMemoryRequirements2(device, &req_info, &req);

   /* Reading memory that is not cached would take many times as long. */
   const VkMemoryPropertyFlags mapped =
      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
   const uint32_t allowed = req.memoryRequirements.memoryTypeBits;
   uint32_t type = vn_android_memory_type(dev, allowed, mapped | VK_MEMORY_PROPERTY_HOST_CACHED_BIT);
   if (type == UINT32_MAX)
      type = vn_android_memory_type(dev, allowed, mapped);
   if (type == UINT32_MAX)
      return VK_ERROR_OUT_OF_DEVICE_MEMORY;

   const VkMemoryAllocateInfo alloc_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
      .allocationSize = req.memoryRequirements.size,
      .memoryTypeIndex = type,
   };
   result = vn_AllocateMemory(device, &alloc_info, NULL, &w->memory);
   if (result != VK_SUCCESS)
      return result;
   const VkBindBufferMemoryInfo bind = {
      .sType = VK_STRUCTURE_TYPE_BIND_BUFFER_MEMORY_INFO,
      .buffer = w->buffer,
      .memory = w->memory,
   };
   result = vn_BindBufferMemory2(device, 1, &bind);
   if (result == VK_SUCCESS) {
      const VkMemoryMapInfo map_info = {
         .sType = VK_STRUCTURE_TYPE_MEMORY_MAP_INFO,
         .memory = w->memory,
         .size = VK_WHOLE_SIZE,
      };
      result = vn_MapMemory2(device, &map_info, &w->copy);
   }
   if (result != VK_SUCCESS)
      return result;

   const VkFenceCreateInfo fence_info = { .sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO };
   return vn_CreateFence(device, &fence_info, NULL, &w->fence);
}

/* The commands that copy the picture. They are the same for every frame. */
static VkResult
vn_android_window_record(struct vn_device *dev, struct vn_image *img, uint32_t family)
{
   struct vn_android_window *w = img->wsi.window;
   const VkDevice device = vn_device_to_handle(dev);
   if (w->pool && w->family == family)
      return VK_SUCCESS;
   vn_DestroyCommandPool(device, w->pool, NULL);
   w->pool = VK_NULL_HANDLE;
   w->family = family;

   const VkCommandPoolCreateInfo pool_info = {
      .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
      .queueFamilyIndex = family,
   };
   VkResult result = vn_CreateCommandPool(device, &pool_info, NULL, &w->pool);
   if (result != VK_SUCCESS)
      return result;
   const VkCommandBufferAllocateInfo cmd_info = {
      .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
      .commandPool = w->pool,
      .level = VK_COMMAND_BUFFER_LEVEL_PRIMARY,
      .commandBufferCount = 1,
   };
   const VkCommandBufferBeginInfo begin = { .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO };
   result = vn_AllocateCommandBuffers(device, &cmd_info, &w->cmd);
   if (result == VK_SUCCESS)
      result = vn_BeginCommandBuffer(w->cmd, &begin);
   if (result != VK_SUCCESS)
      goto fail;

   const VkImageSubresourceRange range = { VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1 };
   VkImageMemoryBarrier barrier = {
      .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
      .srcAccessMask = VK_ACCESS_MEMORY_WRITE_BIT,
      .dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT,
      .oldLayout = VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
      .newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
      .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .image = vn_image_to_handle(img),
      .subresourceRange = range,
   };
   vn_CmdPipelineBarrier(w->cmd, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         0, 0, NULL, 0, NULL, 1, &barrier);
   const VkBufferImageCopy region = {
      .bufferRowLength = w->row,
      .imageSubresource = { VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1 },
      .imageExtent = w->extent,
   };
   vn_CmdCopyImageToBuffer(w->cmd, vn_image_to_handle(img), VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                           w->buffer, 1, &region);
   /* The app may go on with the picture as it was. */
   barrier.srcAccessMask = 0;
   barrier.dstAccessMask = 0;
   barrier.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
   barrier.newLayout = VK_IMAGE_LAYOUT_PRESENT_SRC_KHR;
   const VkBufferMemoryBarrier visible = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER,
      .srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
      .dstAccessMask = VK_ACCESS_HOST_READ_BIT,
      .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
      .buffer = w->buffer,
      .size = VK_WHOLE_SIZE,
   };
   vn_CmdPipelineBarrier(w->cmd, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         VK_PIPELINE_STAGE_HOST_BIT | VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                         0, 0, NULL, 1, &visible, 1, &barrier);
   result = vn_EndCommandBuffer(w->cmd);
   if (result == VK_SUCCESS)
      return VK_SUCCESS;

fail:
   vn_DestroyCommandPool(device, w->pool, NULL);
   w->pool = VK_NULL_HANDLE;
   return result;
}

VkResult
vn_QueueSignalReleaseImageANDROID(VkQueue _queue,
                                  uint32_t waitSemaphoreCount,
                                  const VkSemaphore *pWaitSemaphores,
                                  VkImage image,
                                  int *pNativeFenceFd)
{
   struct vn_queue *queue = vn_queue_from_handle(_queue);
   struct vn_device *dev = (void *)queue->base.vk.base.device;
   const VkDevice device = vn_device_to_handle(dev);
   struct vn_image *img = vn_image_from_handle(image);
   struct vn_android_window *w = img->wsi.window;
   *pNativeFenceFd = -1;  /* the picture is complete when this returns */
   if (!w)
      return vn_error(dev->instance, VK_ERROR_INVALID_EXTERNAL_HANDLE);

   VkResult result = vn_android_window_record(dev, img, queue->base.vk.queue_family_index);
   if (result != VK_SUCCESS)
      return vn_error(dev->instance, result);

   STACK_ARRAY(VkPipelineStageFlags, stages, MAX2(1, waitSemaphoreCount));
   for (uint32_t i = 0; i < waitSemaphoreCount; i++)
      stages[i] = VK_PIPELINE_STAGE_ALL_COMMANDS_BIT;
   const VkSubmitInfo submit = {
      .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
      .waitSemaphoreCount = waitSemaphoreCount,
      .pWaitSemaphores = pWaitSemaphores,
      .pWaitDstStageMask = stages,
      .commandBufferCount = 1,
      .pCommandBuffers = &w->cmd,
   };
   result = vn_QueueSubmit(_queue, 1, &submit, w->fence);
   STACK_ARRAY_FINISH(stages);
   if (result == VK_SUCCESS)
      result = vn_WaitForFences(device, 1, &w->fence, VK_TRUE, UINT64_MAX);
   if (result == VK_SUCCESS)
      result = vn_ResetFences(device, 1, &w->fence);
   if (result != VK_SUCCESS)
      return vn_error(dev->instance, result);

   memcpy(w->pixels, w->copy, w->bytes);
   return VK_SUCCESS;
}

VkResult
vn_android_image_from_anb(struct vn_device *dev,
                          const VkImageCreateInfo *create_info,
                          const VkNativeBufferANDROID *anb_info,
                          const VkAllocationCallbacks *alloc,
                          struct vn_image **out_img)
{
   const VkDevice device = vn_device_to_handle(dev);
   struct vn_image *img = NULL;

   /* The encoder leaves out the structures that only Android knows. */
   VkImageCreateInfo local = *create_info;
   local.usage |= VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
   local.tiling = VK_IMAGE_TILING_OPTIMAL;
   VkResult result = vn_image_create(dev, &local, alloc, &img);
   if (result != VK_SUCCESS)
      return result;

   /* Present layouts become ordinary ones, no other device takes part. */
   img->wsi.is_wsi = true;
   img->wsi.is_prime_blit_src = true;
   img->wsi.tiling_override = local.tiling;

   const VkMemoryRequirements *req = &img->requirements[0].memory.memoryRequirements;
   uint32_t type = vn_android_memory_type(dev, req->memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
   if (type == UINT32_MAX)
      type = ffs(req->memoryTypeBits) - 1;
   const VkMemoryDedicatedAllocateInfo dedicated = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO,
      .image = vn_image_to_handle(img),
   };
   const VkMemoryAllocateInfo memory_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
      .pNext = &dedicated,
      .allocationSize = req->size,
      .memoryTypeIndex = type,
   };
   VkDeviceMemory memory;
   result = vn_AllocateMemory(device, &memory_info, alloc, &memory);
   if (result != VK_SUCCESS)
      goto fail;
   img->wsi.memory = vn_device_memory_from_handle(memory);
   img->wsi.memory_owned = true;

   const VkBindImageMemoryInfo bind_info = {
      .sType = VK_STRUCTURE_TYPE_BIND_IMAGE_MEMORY_INFO,
      .image = vn_image_to_handle(img),
      .memory = memory,
   };
   result = vn_BindImageMemory2(device, 1, &bind_info);
   if (result != VK_SUCCESS)
      goto fail;

   img->wsi.window = vk_zalloc(&dev->base.vk.alloc, sizeof(*img->wsi.window), 8,
                               VK_SYSTEM_ALLOCATION_SCOPE_OBJECT);
   result = img->wsi.window ? vn_android_window_init(dev, img->wsi.window, create_info, anb_info)
                            : VK_ERROR_OUT_OF_HOST_MEMORY;
   if (result != VK_SUCCESS)
      goto fail;

   *out_img = img;
   return VK_SUCCESS;

fail:
   vn_DestroyImage(device, vn_image_to_handle(img), alloc);
   return result;
}

/* A second image for the memory of a swapchain image, for example for groups
 * of devices. Android's loader does not offer that for one device.
 */
struct vn_device_memory *
vn_android_get_wsi_memory_from_bind_info(UNUSED struct vn_device *dev,
                                         UNUSED const VkBindImageMemoryInfo *bind_info)
{
   return NULL;
}

/* AHardwareBuffer is not offered: the card cannot reach that memory. */
bool
vn_android_get_drm_format_modifier_info(UNUSED const VkPhysicalDeviceImageFormatInfo2 *format_info,
                                        UNUSED VkPhysicalDeviceImageDrmFormatModifierInfoEXT *out_info)
{
   return false;
}

const VkFormat *
vn_android_format_to_view_formats(UNUSED VkFormat format, uint32_t *out_count)
{
   *out_count = 0;
   return NULL;
}

VkFormat
vn_android_drm_format_to_vk_format(UNUSED uint32_t format)
{
   return VK_FORMAT_UNDEFINED;
}

VkResult
vn_android_device_import_ahb(UNUSED struct vn_device *dev,
                             UNUSED struct vn_device_memory *mem,
                             UNUSED const struct VkMemoryDedicatedAllocateInfo *dedicated_info)
{
   return VK_ERROR_INVALID_EXTERNAL_HANDLE;
}

uint32_t
vn_android_get_ahb_buffer_memory_type_bits(UNUSED struct vn_device *dev)
{
   return 0;
}

uint64_t
vn_android_gralloc_get_shared_present_usage(void)
{
   return 0;
}
