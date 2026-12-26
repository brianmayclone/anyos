/* SPDX-License-Identifier: MIT
 *
 * Android games bring their textures as ETC2 or ASTC. Graphics cards of PCs
 * mostly do not know these formats. Venus offers them all the same: such an
 * image has ordinary texels on the card, and a copy from a buffer into it goes
 * through a compute shader first:
 *
 *    buffer of the app -> own buffer -> shader -> own buffer -> image
 *
 * The shaders reach their buffers by address. So they need no descriptors, and
 * only the pipeline and some push constants of the app have to be put back.
 */
#include "vn_unpack.h"

#include "util/texcompress_astc_luts_wrap.h"
#include "vk_enum_to_str.h"

#include "vn_buffer.h"
#include "vn_command_buffer.h"
#include "vn_device.h"
#include "vn_device_memory.h"
#include "vn_image.h"
#include "vn_instance.h"
#include "vn_physical_device.h"
#include "vn_pipeline.h"

static const uint32_t unpack_etc2_spv[] = {
#include "unpack_etc2.spv.h"
};
static const uint32_t unpack_astc_spv[] = {
#include "unpack_astc.spv.h"
};

/* as in unpack_etc2.comp */
enum vn_unpack_kind {
   VN_UNPACK_RGB,
   VN_UNPACK_RGB_A1,
   VN_UNPACK_RGBA,
   VN_UNPACK_R11,
   VN_UNPACK_R11_SIGNED,
   VN_UNPACK_RG11,
   VN_UNPACK_RG11_SIGNED,
   VN_UNPACK_ASTC,
};

#define VN_UNPACK_CHUNK_SIZE (4ull * 1024 * 1024)
/* Free memory that a command pool keeps for the next textures. */
#define VN_UNPACK_KEEP_SIZE (32ull * 1024 * 1024)
#define VN_UNPACK_ALIGN 256

struct vn_unpack_chunk {
   struct list_head head;
   VkBuffer buffer;
   VkDeviceMemory memory;
   VkDeviceAddress address;
   VkDeviceSize size;
   VkDeviceSize used;
};

static const uint8_t astc_sizes[VN_UNPACK_ASTC_SIZES][2] = {
   { 4, 4 }, { 5, 4 },  { 5, 5 },  { 6, 5 },  { 6, 6 },   { 8, 5 },   { 8, 6 },
   { 8, 8 }, { 10, 5 }, { 10, 6 }, { 10, 8 }, { 10, 10 }, { 12, 10 }, { 12, 12 },
};

static enum vn_unpack_kind
vn_unpack_kind(VkFormat format)
{
   switch (format) {
   case VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK:
   case VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK:
      return VN_UNPACK_RGB;
   case VK_FORMAT_ETC2_R8G8B8A1_UNORM_BLOCK:
   case VK_FORMAT_ETC2_R8G8B8A1_SRGB_BLOCK:
      return VN_UNPACK_RGB_A1;
   case VK_FORMAT_ETC2_R8G8B8A8_UNORM_BLOCK:
   case VK_FORMAT_ETC2_R8G8B8A8_SRGB_BLOCK:
      return VN_UNPACK_RGBA;
   case VK_FORMAT_EAC_R11_UNORM_BLOCK:
      return VN_UNPACK_R11;
   case VK_FORMAT_EAC_R11_SNORM_BLOCK:
      return VN_UNPACK_R11_SIGNED;
   case VK_FORMAT_EAC_R11G11_UNORM_BLOCK:
      return VN_UNPACK_RG11;
   case VK_FORMAT_EAC_R11G11_SNORM_BLOCK:
      return VN_UNPACK_RG11_SIGNED;
   default:
      return VN_UNPACK_ASTC;
   }
}

/* physical device */

void
vn_unpack_init_physical_device(struct vn_physical_device *physical_dev)
{
   struct vk_features *feats = &physical_dev->base.vk.supported_features;
   const struct vk_properties *props = &physical_dev->base.vk.properties;
   struct vn_unpack_support *support = &physical_dev->unpack;

   if ((feats->textureCompressionETC2 && feats->textureCompressionASTC_LDR) ||
       !feats->bufferDeviceAddress ||
       physical_dev->renderer_version < VK_API_VERSION_1_2)
      return;

   /* The shaders run where the app copies. So leave out the queue families
    * that can copy but not compute, and those behind them: the numbers of the
    * families must stay as they are.
    */
   uint32_t usable = 0;
   while (usable < physical_dev->queue_family_count &&
          (physical_dev->queue_family_properties[usable]
              .queueFamilyProperties.queueFlags &
           VK_QUEUE_COMPUTE_BIT))
      usable++;
   if (!usable)
      return;
   physical_dev->queue_family_count = usable;

   support->etc2 = !feats->textureCompressionETC2;
   support->astc = !feats->textureCompressionASTC_LDR &&
                   props->maxComputeWorkGroupInvocations >= 12 * 12;
   feats->textureCompressionETC2 = true;
   feats->textureCompressionASTC_LDR |= support->astc;
}

/* The texels come only through copies, and an app cannot write to them. */
void
vn_unpack_limit_format_features(VkFormatProperties2 *props)
{
   static const VkFormatFeatureFlags allowed =
      VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT |
      VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT |
      VK_FORMAT_FEATURE_BLIT_SRC_BIT | VK_FORMAT_FEATURE_TRANSFER_SRC_BIT |
      VK_FORMAT_FEATURE_TRANSFER_DST_BIT;

   props->formatProperties.linearTilingFeatures = 0;
   props->formatProperties.bufferFeatures = 0;
   props->formatProperties.optimalTilingFeatures &= allowed;

   vk_foreach_struct(ext, props->pNext) {
      switch ((uint32_t)ext->sType) {
      case VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_3: {
         VkFormatProperties3 *props3 = (void *)ext;
         props3->linearTilingFeatures = 0;
         props3->bufferFeatures = 0;
         props3->optimalTilingFeatures &= allowed;
         break;
      }
      case VK_STRUCTURE_TYPE_DRM_FORMAT_MODIFIER_PROPERTIES_LIST_EXT:
         ((VkDrmFormatModifierPropertiesListEXT *)ext)->drmFormatModifierCount = 0;
         break;
      default:
         break;
      }
   }
}

bool
vn_unpack_image_supported(const VkPhysicalDeviceImageFormatInfo2 *info)
{
   const VkPhysicalDeviceExternalImageFormatInfo *external = vk_find_struct_const(
      info->pNext, PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO);
   return info->type == VK_IMAGE_TYPE_2D &&
          info->tiling == VK_IMAGE_TILING_OPTIMAL &&
          !(info->usage & ~(VK_IMAGE_USAGE_SAMPLED_BIT |
                            VK_IMAGE_USAGE_TRANSFER_SRC_BIT |
                            VK_IMAGE_USAGE_TRANSFER_DST_BIT)) &&
          !(info->flags & (VK_IMAGE_CREATE_BLOCK_TEXEL_VIEW_COMPATIBLE_BIT |
                           VK_IMAGE_CREATE_SPARSE_BINDING_BIT)) &&
          !(external && external->handleType);
}

/* device */

/* The card does not know the features that the driver adds, and the shaders
 * need buffer addresses even if the app does not ask for them. The structures
 * of the app stay untouched, so all of them are copied into *storage.
 */
const VkDeviceCreateInfo *
vn_unpack_fix_device_info(const struct vn_physical_device *physical_dev,
                          const VkDeviceCreateInfo *info,
                          const VkAllocationCallbacks *alloc,
                          VkDeviceCreateInfo *local,
                          void **storage)
{
   const struct vn_unpack_support *support = &physical_dev->unpack;
   *storage = NULL;
   if (!support->etc2 && !support->astc)
      return info;

   size_t size = sizeof(VkPhysicalDeviceFeatures) +
                 sizeof(VkPhysicalDeviceBufferDeviceAddressFeatures);
   vk_foreach_struct_const(src, info->pNext)
      size += align(vk_structure_type_size((const void *)src), 8);
   uint8_t *next = vk_zalloc(alloc, size + 16, VN_DEFAULT_ALIGN,
                             VK_SYSTEM_ALLOCATION_SCOPE_COMMAND);
   if (!next)
      return NULL;
   *storage = next;
   *local = *info;

   VkPhysicalDeviceFeatures *feats = NULL;
   if (info->pEnabledFeatures) {
      feats = (void *)next;
      *feats = *info->pEnabledFeatures;
      local->pEnabledFeatures = feats;
      next += align(sizeof(*feats), 8);
   }

   bool has_address = false;
   VkBaseOutStructure *tail = (void *)local;
   vk_foreach_struct_const(src, info->pNext) {
      const size_t src_size = vk_structure_type_size((const void *)src);
      if (src_size < sizeof(*src))
         continue;   /* the renderer would not know it either */
      VkBaseOutStructure *dst = (void *)next;
      next += align(src_size, 8);
      memcpy(dst, src, src_size);
      tail->pNext = dst;
      tail = dst;

      switch ((uint32_t)src->sType) {
      case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2:
         feats = &((VkPhysicalDeviceFeatures2 *)dst)->features;
         break;
      case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES:
         ((VkPhysicalDeviceVulkan12Features *)dst)->bufferDeviceAddress = true;
         has_address = true;
         break;
      case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BUFFER_DEVICE_ADDRESS_FEATURES:
         ((VkPhysicalDeviceBufferDeviceAddressFeatures *)dst)->bufferDeviceAddress = true;
         has_address = true;
         break;
      default:
         break;
      }
   }
   if (!has_address) {
      VkPhysicalDeviceBufferDeviceAddressFeatures *address = (void *)next;
      address->sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BUFFER_DEVICE_ADDRESS_FEATURES;
      address->bufferDeviceAddress = true;
      tail->pNext = (void *)address;
      tail = (void *)address;
   }
   tail->pNext = NULL;

   if (feats) {
      if (support->etc2)
         feats->textureCompressionETC2 = false;
      if (support->astc)
         feats->textureCompressionASTC_LDR = false;
   }
   return local;
}

void
vn_unpack_init(struct vn_unpack *unpack)
{
   simple_mtx_init(&unpack->mutex, mtx_plain);
}

void
vn_unpack_fini(struct vn_device *dev)
{
   const VkDevice device = vn_device_to_handle(dev);
   struct vn_unpack *unpack = &dev->unpack;
   vn_DestroyPipeline(device, unpack->etc2, NULL);
   for (uint32_t i = 0; i < VN_UNPACK_ASTC_SIZES; i++)
      vn_DestroyPipeline(device, unpack->astc[i], NULL);
   vn_DestroyPipelineLayout(device, unpack->layout, NULL);
   vn_DestroyBuffer(device, unpack->luts, NULL);
   vn_FreeMemory(device, unpack->luts_memory, NULL);
   simple_mtx_destroy(&unpack->mutex);
}

/* A buffer with memory of its own that the shaders can address. */
static VkResult
vn_unpack_create_buffer(struct vn_device *dev,
                        VkDeviceSize size,
                        VkMemoryPropertyFlags wanted,
                        VkBuffer *out_buffer,
                        VkDeviceMemory *out_memory,
                        VkDeviceAddress *out_address)
{
   const VkDevice device = vn_device_to_handle(dev);
   const VkBufferCreateInfo buffer_info = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
      .size = size,
      .usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT |
               VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT |
               VK_BUFFER_USAGE_TRANSFER_SRC_BIT |
               VK_BUFFER_USAGE_TRANSFER_DST_BIT,
   };
   VkBuffer buffer = VK_NULL_HANDLE;
   VkDeviceMemory memory = VK_NULL_HANDLE;
   VkResult result = vn_CreateBuffer(device, &buffer_info, NULL, &buffer);
   if (result != VK_SUCCESS)
      return result;

   const VkBufferMemoryRequirementsInfo2 req_info = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_MEMORY_REQUIREMENTS_INFO_2,
      .buffer = buffer,
   };
   VkMemoryRequirements2 req = { .sType = VK_STRUCTURE_TYPE_MEMORY_REQUIREMENTS_2 };
   vn_GetBufferMemoryRequirements2(device, &req_info, &req);

   const VkPhysicalDeviceMemoryProperties *props =
      &dev->physical_device->memory_properties;
   uint32_t type = UINT32_MAX;
   for (uint32_t i = 0; i < props->memoryTypeCount && type == UINT32_MAX; i++) {
      if ((req.memoryRequirements.memoryTypeBits & (1u << i)) &&
          (props->memoryTypes[i].propertyFlags & wanted) == wanted)
         type = i;
   }
   if (type == UINT32_MAX) {
      result = VK_ERROR_OUT_OF_DEVICE_MEMORY;
      goto fail;
   }

   const VkMemoryAllocateFlagsInfo flags_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO,
      .flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT,
   };
   const VkMemoryAllocateInfo alloc_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
      .pNext = &flags_info,
      .allocationSize = req.memoryRequirements.size,
      .memoryTypeIndex = type,
   };
   result = vn_AllocateMemory(device, &alloc_info, NULL, &memory);
   if (result != VK_SUCCESS)
      goto fail;
   const VkBindBufferMemoryInfo bind = {
      .sType = VK_STRUCTURE_TYPE_BIND_BUFFER_MEMORY_INFO,
      .buffer = buffer,
      .memory = memory,
   };
   result = vn_BindBufferMemory2(device, 1, &bind);
   if (result != VK_SUCCESS)
      goto fail;

   const VkBufferDeviceAddressInfo address_info = {
      .sType = VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO,
      .buffer = buffer,
   };
   *out_address = vn_GetBufferDeviceAddress(device, &address_info);
   *out_buffer = buffer;
   *out_memory = memory;
   return VK_SUCCESS;

fail:
   vn_DestroyBuffer(device, buffer, NULL);
   vn_FreeMemory(device, memory, NULL);
   return result;
}

/* The tables for ASTC, all as words. The first five words say where the first
 * five tables start.
 */
static VkResult
vn_unpack_create_luts(struct vn_device *dev)
{
   struct vn_unpack *unpack = &dev->unpack;
   astc_decoder_lut_holder holder;
   _mesa_init_astc_decoder_luts(&holder);
   const struct {
      const astc_decoder_lut *lut;
      uint32_t bytes;   /* of one entry */
   } luts[] = {
      { &holder.color_endpoint, 8 },  { &holder.color_endpoint_unquant, 1 },
      { &holder.weights, 4 },         { &holder.weights_unquant, 1 },
      { &holder.trits_quints, 2 },
   };

   uint32_t words = ARRAY_SIZE(luts);
   for (uint32_t i = 0; i < ARRAY_SIZE(luts); i++)
      words += luts[i].lut->size_B / MIN2(luts[i].bytes, 4);
   const void *partitions[VN_UNPACK_ASTC_SIZES];
   uint32_t partition_size[VN_UNPACK_ASTC_SIZES];
   for (uint32_t i = 0; i < VN_UNPACK_ASTC_SIZES; i++) {
      unsigned width, height;
      partitions[i] = _mesa_get_astc_decoder_partition_table(
         astc_sizes[i][0], astc_sizes[i][1], &width, &height);
      partition_size[i] = width * height;
      unpack->tables[i] = words;
      words += DIV_ROUND_UP(partition_size[i], 4);
   }

   const VkDevice device = vn_device_to_handle(dev);
   VkBuffer buffer;
   VkDeviceMemory memory;
   VkDeviceAddress address;
   VkResult result = vn_unpack_create_buffer(
      dev, words * 4ull,
      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
      &buffer, &memory, &address);
   if (result != VK_SUCCESS)
      return result;
   uint32_t *map;
   const VkMemoryMapInfo map_info = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_MAP_INFO,
      .memory = memory,
      .size = VK_WHOLE_SIZE,
   };
   result = vn_MapMemory2(device, &map_info, (void **)&map);
   if (result != VK_SUCCESS) {
      vn_DestroyBuffer(device, buffer, NULL);
      vn_FreeMemory(device, memory, NULL);
      return result;
   }

   uint32_t at = ARRAY_SIZE(luts);
   for (uint32_t i = 0; i < ARRAY_SIZE(luts); i++) {
      const uint32_t bytes = MIN2(luts[i].bytes, 4);
      const uint32_t count = luts[i].lut->size_B / bytes;
      const uint8_t *data = luts[i].lut->data;
      map[i] = at;
      for (uint32_t j = 0; j < count; j++) {
         uint32_t word = 0;
         memcpy(&word, data + j * bytes, bytes);
         map[at++] = word;
      }
   }
   for (uint32_t i = 0; i < VN_UNPACK_ASTC_SIZES; i++)
      memcpy(map + unpack->tables[i], partitions[i], partition_size[i]);
   vn_UnmapMemory2(device, &(VkMemoryUnmapInfo){
      .sType = VK_STRUCTURE_TYPE_MEMORY_UNMAP_INFO, .memory = memory });

   unpack->luts = buffer;
   unpack->luts_memory = memory;
   unpack->luts_address = address;
   return VK_SUCCESS;
}

static VkResult
vn_unpack_create_pipeline(struct vn_device *dev,
                          const uint32_t *code,
                          size_t code_size,
                          const uint8_t *block,
                          VkPipeline *pipeline)
{
   const VkDevice device = vn_device_to_handle(dev);
   const VkShaderModuleCreateInfo module_info = {
      .sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
      .codeSize = code_size,
      .pCode = code,
   };
   VkShaderModule module;
   VkResult result = vn_CreateShaderModule(device, &module_info, NULL, &module);
   if (result != VK_SUCCESS)
      return result;

   const uint32_t values[2] = { block ? block[0] : 0, block ? block[1] : 0 };
   const VkSpecializationMapEntry entries[2] = { { 0, 0, 4 }, { 1, 4, 4 } };
   const VkSpecializationInfo spec = { 2, entries, sizeof(values), values };
   const VkComputePipelineCreateInfo info = {
      .sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
      .stage = {
         .sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
         .stage = VK_SHADER_STAGE_COMPUTE_BIT,
         .module = module,
         .pName = "main",
         .pSpecializationInfo = block ? &spec : NULL,
      },
      .layout = dev->unpack.layout,
   };
   VkPipeline created = VK_NULL_HANDLE;
   result = vn_CreateComputePipelines(device, VK_NULL_HANDLE, 1, &info, NULL, &created);
   vn_DestroyShaderModule(device, module, NULL);
   if (result == VK_SUCCESS)
      *pipeline = created;
   return result;
}

static uint32_t
vn_unpack_astc_index(VkFormat format)
{
   for (uint32_t i = 0; i < VN_UNPACK_ASTC_SIZES; i++) {
      if (astc_sizes[i][0] == vk_format_get_blockwidth(format) &&
          astc_sizes[i][1] == vk_format_get_blockheight(format))
         return i;
   }
   unreachable("not an ASTC format");
}

static VkPipeline
vn_unpack_get_pipeline(struct vn_device *dev, VkFormat format)
{
   struct vn_unpack *unpack = &dev->unpack;
   const bool astc = vn_unpack_kind(format) == VN_UNPACK_ASTC;
   const uint32_t index = astc ? vn_unpack_astc_index(format) : 0;
   VkPipeline *pipeline = astc ? &unpack->astc[index] : &unpack->etc2;
   VkResult result = VK_SUCCESS;

   simple_mtx_lock(&unpack->mutex);
   if (!unpack->layout) {
      const VkPushConstantRange range = {
         .stageFlags = VK_SHADER_STAGE_COMPUTE_BIT,
         .size = sizeof(struct vn_unpack_params),
      };
      const VkPipelineLayoutCreateInfo info = {
         .sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
         .pushConstantRangeCount = 1,
         .pPushConstantRanges = &range,
      };
      result = vn_CreatePipelineLayout(vn_device_to_handle(dev), &info, NULL,
                                       &unpack->layout);
      if (result != VK_SUCCESS)
         unpack->layout = VK_NULL_HANDLE;
   }
   if (result == VK_SUCCESS && astc && !unpack->luts)
      result = vn_unpack_create_luts(dev);
   if (result == VK_SUCCESS && !*pipeline) {
      result = astc ? vn_unpack_create_pipeline(dev, unpack_astc_spv, sizeof(unpack_astc_spv),
                                                astc_sizes[index], pipeline)
                    : vn_unpack_create_pipeline(dev, unpack_etc2_spv, sizeof(unpack_etc2_spv),
                                                NULL, pipeline);
   }
   const VkPipeline found = result == VK_SUCCESS ? *pipeline : VK_NULL_HANDLE;
   simple_mtx_unlock(&unpack->mutex);

   if (!found)
      vn_log(dev->instance, "no pipeline to unpack textures: %d", result);
   return found;
}

/* command buffer */

static void
vn_unpack_chunk_destroy(struct vn_command_pool *pool, struct vn_unpack_chunk *chunk)
{
   const VkDevice device = vn_device_to_handle((struct vn_device *)pool->base.vk.base.device);
   vn_DestroyBuffer(device, chunk->buffer, NULL);
   vn_FreeMemory(device, chunk->memory, NULL);
   vk_free(&pool->base.vk.alloc, chunk);
}

void
vn_unpack_pool_trim(struct vn_command_pool *pool)
{
   list_for_each_entry_safe(struct vn_unpack_chunk, chunk, &pool->unpack_chunks, head)
      vn_unpack_chunk_destroy(pool, chunk);
   list_inithead(&pool->unpack_chunks);
   pool->unpack_kept = 0;
}

void
vn_unpack_cmd_reset(struct vn_command_buffer *cmd)
{
   struct vn_command_pool *pool = vn_cmd_pool(cmd);
   list_for_each_entry_safe(struct vn_unpack_chunk, chunk, &cmd->unpack.chunks, head) {
      list_del(&chunk->head);
      if (pool->unpack_kept + chunk->size <= VN_UNPACK_KEEP_SIZE) {
         chunk->used = 0;
         pool->unpack_kept += chunk->size;
         list_add(&chunk->head, &pool->unpack_chunks);
      } else {
         vn_unpack_chunk_destroy(pool, chunk);
      }
   }
   memset(&cmd->unpack, 0, sizeof(cmd->unpack));
   list_inithead(&cmd->unpack.chunks);
}

/* Memory that stays with the command buffer until it is reset. */
static struct vn_unpack_chunk *
vn_unpack_alloc(struct vn_command_buffer *cmd, VkDeviceSize size, VkDeviceSize *offset)
{
   struct vn_command_pool *pool = vn_cmd_pool(cmd);
   size = align64(size, VN_UNPACK_ALIGN);

   if (!list_is_empty(&cmd->unpack.chunks)) {
      struct vn_unpack_chunk *last =
         list_last_entry(&cmd->unpack.chunks, struct vn_unpack_chunk, head);
      if (last->size - last->used >= size) {
         *offset = last->used;
         last->used += size;
         return last;
      }
   }

   struct vn_unpack_chunk *chunk = NULL;
   list_for_each_entry(struct vn_unpack_chunk, kept, &pool->unpack_chunks, head) {
      if (kept->size >= size) {
         chunk = kept;
         list_del(&chunk->head);
         pool->unpack_kept -= chunk->size;
         break;
      }
   }
   if (!chunk) {
      chunk = vk_zalloc(&pool->base.vk.alloc, sizeof(*chunk), VN_DEFAULT_ALIGN,
                        VK_SYSTEM_ALLOCATION_SCOPE_OBJECT);
      if (!chunk)
         return NULL;
      chunk->size = MAX2(size, VN_UNPACK_CHUNK_SIZE);
      if (vn_unpack_create_buffer((struct vn_device *)pool->base.vk.base.device, chunk->size,
                                  VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, &chunk->buffer,
                                  &chunk->memory, &chunk->address) != VK_SUCCESS) {
         vk_free(&pool->base.vk.alloc, chunk);
         return NULL;
      }
   }
   list_addtail(&chunk->head, &cmd->unpack.chunks);
   chunk->used = size;
   *offset = 0;
   return chunk;
}

void
vn_unpack_track_push(struct vn_unpack_cmd *state,
                     VkPipelineLayout layout,
                     VkShaderStageFlags stages,
                     uint32_t offset,
                     uint32_t size,
                     const void *values)
{
   if (state->busy || offset >= sizeof(state->values))
      return;
   size = MIN2(size, sizeof(state->values) - offset);
   memcpy(state->values + offset, values, size);

   const struct vn_unpack_push push = { layout, stages, offset, size };
   uint32_t i = 0;
   while (i < state->push_count && memcmp(&state->pushes[i], &push, sizeof(push)))
      i++;
   if (i == state->push_count && i < VN_UNPACK_PUSHES)
      state->push_count++;
   else if (i == state->push_count)
      i = 0;   /* full: forget the oldest */
   for (; i + 1 < state->push_count; i++)
      state->pushes[i] = state->pushes[i + 1];
   state->pushes[state->push_count - 1] = push;
}

static void
vn_unpack_barrier(VkCommandBuffer cmd,
                  VkPipelineStageFlags src_stage,
                  VkAccessFlags src_access,
                  VkPipelineStageFlags dst_stage,
                  VkAccessFlags dst_access)
{
   const VkMemoryBarrier barrier = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER,
      .srcAccessMask = src_access,
      .dstAccessMask = dst_access,
   };
   vn_CmdPipelineBarrier(cmd, src_stage, dst_stage, 0, 1, &barrier, 0, NULL, 0, NULL);
}

/* One region on its way through the shader. */
struct vn_unpack_job {
   struct vn_unpack_params params;
   uint32_t slices;
   VkBuffer texels;
   VkBufferImageCopy copy;
};

/* Copies the packed blocks of a region and prepares the rest. */
static bool
vn_unpack_prepare(struct vn_command_buffer *cmd,
                  VkBuffer buffer,
                  const struct vn_image *img,
                  const VkBufferImageCopy *region,
                  struct vn_unpack_job *job)
{
   const VkFormat format = img->packed_format;
   const VkFormat plain = vn_unpack_format(&((struct vn_device *)cmd->base.vk.base.device)->physical_device->unpack, format);
   const uint32_t bw = vk_format_get_blockwidth(format);
   const uint32_t bh = vk_format_get_blockheight(format);
   const uint32_t block = vk_format_get_blocksize(format);
   const uint32_t texel = vk_format_get_blocksize(plain);
   const VkExtent3D *extent = &region->imageExtent;

   const uint32_t across = DIV_ROUND_UP(extent->width, bw);
   const uint32_t down = DIV_ROUND_UP(extent->height, bh);
   const uint64_t src_row =
      (uint64_t)DIV_ROUND_UP(region->bufferRowLength ? region->bufferRowLength : extent->width, bw) * block;
   const uint64_t src_slice =
      DIV_ROUND_UP(region->bufferImageHeight ? region->bufferImageHeight : extent->height, bh) * src_row;
   const uint32_t slices =
      vk_image_subresource_layer_count(&img->base.vk, &region->imageSubresource);
   if (!across || !down || !slices)
      return false;
   const VkDeviceSize src_size = (slices - 1) * src_slice + (down - 1) * src_row + across * block;
   /* Two texels of 16 bits share a word, and all blocks are 4 texels wide. */
   const uint64_t dst_row = (uint64_t)across * bw * texel;
   const uint64_t dst_slice = dst_row * down * bh;

   VkDeviceSize src_offset, dst_offset;
   const struct vn_unpack_chunk *src = vn_unpack_alloc(cmd, src_size, &src_offset);
   const struct vn_unpack_chunk *dst =
      src ? vn_unpack_alloc(cmd, dst_slice * slices, &dst_offset) : NULL;
   if (!dst) {
      cmd->base.vk.state = MESA_VK_COMMAND_BUFFER_STATE_INVALID;
      return false;
   }

   const VkBufferCopy copy = {
      .srcOffset = region->bufferOffset,
      .dstOffset = src_offset,
      .size = src_size,
   };
   vn_CmdCopyBuffer(vn_command_buffer_to_handle(cmd), buffer, src->buffer, 1, &copy);

   *job = (struct vn_unpack_job){
      .params = {
         .src = src->address + src_offset,
         .dst = dst->address + dst_offset,
         .blocks = { across, down },
         .src_row = src_row / 4,
         .src_slice = src_slice / 4,
         .dst_row = dst_row / 4,
         .dst_slice = dst_slice / 4,
         .kind = vn_unpack_kind(format),
      },
      .slices = slices,
      .texels = dst->buffer,
      .copy = {
         .bufferOffset = dst_offset,
         .bufferRowLength = across * bw,
         .bufferImageHeight = down * bh,
         .imageSubresource = region->imageSubresource,
         .imageOffset = region->imageOffset,
         .imageExtent = region->imageExtent,
      },
   };
   return true;
}

void
vn_unpack_copy_to_image(struct vn_command_buffer *cmd,
                        VkBuffer buffer,
                        VkImage image,
                        VkImageLayout layout,
                        uint32_t region_count,
                        const VkBufferImageCopy *regions)
{
   const VkCommandBuffer handle = vn_command_buffer_to_handle(cmd);
   struct vn_device *dev = (struct vn_device *)cmd->base.vk.base.device;
   struct vn_unpack *unpack = &dev->unpack;
   struct vn_unpack_cmd *state = &cmd->unpack;
   const struct vn_image *img = vn_image_from_handle(image);
   const bool astc = vn_unpack_kind(img->packed_format) == VN_UNPACK_ASTC;

   const VkPipeline pipeline = vn_unpack_get_pipeline(dev, img->packed_format);
   STACK_ARRAY(struct vn_unpack_job, jobs, region_count);
   if (!pipeline || !jobs) {
      cmd->base.vk.state = MESA_VK_COMMAND_BUFFER_STATE_INVALID;
      STACK_ARRAY_FINISH(jobs);
      return;
   }

   state->busy = true;
   uint32_t count = 0;
   for (uint32_t i = 0; i < region_count; i++) {
      if (vn_unpack_prepare(cmd, buffer, img, &regions[i], &jobs[count]))
         count++;
   }

   if (count) {
      vn_unpack_barrier(handle, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
                        VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_ACCESS_SHADER_READ_BIT);
      vn_CmdBindPipeline(handle, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
      for (uint32_t i = 0; i < count; i++) {
         struct vn_unpack_params *params = &jobs[i].params;
         if (astc) {
            params->luts = unpack->luts_address;
            params->table = unpack->tables[vn_unpack_astc_index(img->packed_format)];
         }
         vn_CmdPushConstants(handle, unpack->layout, VK_SHADER_STAGE_COMPUTE_BIT, 0,
                             sizeof(*params), params);
         /* a group is one block of ASTC, or 8x8 blocks of ETC2 */
         const uint32_t group = astc ? 1 : 8;
         vn_CmdDispatch(handle, DIV_ROUND_UP(params->blocks[0], group),
                        DIV_ROUND_UP(params->blocks[1], group), jobs[i].slices);
      }
      vn_unpack_barrier(handle, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_ACCESS_SHADER_WRITE_BIT,
                        VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_READ_BIT);
      for (uint32_t i = 0; i < count; i++)
         vn_CmdCopyBufferToImage(handle, jobs[i].texels, image, layout, 1, &jobs[i].copy);

      if (state->pipeline)
         vn_CmdBindPipeline(handle, VK_PIPELINE_BIND_POINT_COMPUTE, state->pipeline);
      for (uint32_t i = 0; i < state->push_count; i++) {
         const struct vn_unpack_push *push = &state->pushes[i];
         vn_CmdPushConstants(handle, push->layout, push->stages, push->offset, push->size,
                             state->values + push->offset);
      }
   }
   state->busy = false;
   STACK_ARRAY_FINISH(jobs);
}
