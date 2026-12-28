/* Pictures with separate brightness and color, as decoders and cameras make them, read by a shader.
   The width is no multiple of 16, so that the rows are longer than the picture. */
#define VK_USE_PLATFORM_ANDROID_KHR
#include <android/hardware_buffer.h>
#include <android/hardware_buffer_jni.h>
#include <android/log.h>
#include <jni.h>
#include <stdio.h>
#include <stdlib.h>
#include <vulkan/vulkan.h>
#include "corners.comp.h"

enum { WIDTH = 100, HEIGHT = 60, YV12 = 0x32315659 };
static char wrong[200];
#define NEED(call) do { int r_ = (int)(call); if (r_) { snprintf(wrong, sizeof wrong, "%s: %d", #call, r_); return wrong; } } while (0)

/* Red, green, blue and gray in BT.601 with the limited range. */
static const uint8_t parts[4][3] = {{81, 90, 240}, {145, 54, 34}, {41, 240, 110}, {126, 128, 128}};
static const uint8_t expected[4][3] = {{255, 0, 0}, {0, 255, 0}, {0, 0, 255}, {128, 128, 128}};

static VkPhysicalDevice physical;
static VkDevice device;
static VkQueue queue;

static const char *start(void) {
  VkInstance instance;
  const VkApplicationInfo app = {VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1};
  NEED(vkCreateInstance(&(VkInstanceCreateInfo){VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app}, NULL, &instance));
  uint32_t count = 1;
  if (vkEnumeratePhysicalDevices(instance, &count, &physical) < 0 || !count) return "no card";
  const float priority = 1;
  const char *const names[] = {"VK_ANDROID_external_memory_android_hardware_buffer", "VK_EXT_queue_family_foreign"};
  const VkPhysicalDeviceSamplerYcbcrConversionFeatures ycbcr = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES, .samplerYcbcrConversion = VK_TRUE};
  NEED(vkCreateDevice(physical, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .pNext = &ycbcr, .queueCreateInfoCount = 1,
      .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1, .pQueuePriorities = &priority},
      .enabledExtensionCount = 2, .ppEnabledExtensionNames = names}, NULL, &device));
  vkGetDeviceQueue(device, 0, 0, &queue);
  return NULL;
}

static const char *draw(AHardwareBuffer *b, int width, int height) {
  AHardwareBuffer_Planes p;
  NEED(AHardwareBuffer_lockPlanes(b, AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, -1, NULL, &p));
  if (p.planeCount != 3) return "planes";
  for (int n = 0; n < 3; n++)
    for (int y = 0; y < height >> (n > 0); y++)
      for (int x = 0; x < width >> (n > 0); x++)
        ((uint8_t *)p.planes[n].data)[y * p.planes[n].rowStride + x * p.planes[n].pixelStride] =
            parts[(y << (n > 0)) / (height / 2) * 2 + (x << (n > 0)) / (width / 2)][n];
  NEED(AHardwareBuffer_unlock(b, NULL));
  return NULL;
}

static const char *show(AHardwareBuffer *b) {
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(b, &desc);
  const uint32_t kind = desc.format;
  const char *bad = draw(b, desc.width, desc.height);
  if (bad) return bad;

  PFN_vkGetAndroidHardwareBufferPropertiesANDROID describe = (void *)vkGetDeviceProcAddr(device, "vkGetAndroidHardwareBufferPropertiesANDROID");
  VkAndroidHardwareBufferFormatPropertiesANDROID format = {VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_FORMAT_PROPERTIES_ANDROID};
  VkAndroidHardwareBufferPropertiesANDROID all = {VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_PROPERTIES_ANDROID, .pNext = &format};
  NEED(describe(device, b, &all));

  const VkExternalFormatANDROID external = {VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID, .externalFormat = format.externalFormat};
  const VkExternalMemoryImageCreateInfo outside = {VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO, &external,
      VK_EXTERNAL_MEMORY_HANDLE_TYPE_ANDROID_HARDWARE_BUFFER_BIT_ANDROID};
  VkImage image;
  NEED(vkCreateImage(device, &(VkImageCreateInfo){VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, &outside, 0, VK_IMAGE_TYPE_2D, VK_FORMAT_UNDEFINED,
      {desc.width, desc.height, 1}, 1, 1, VK_SAMPLE_COUNT_1_BIT, VK_IMAGE_TILING_OPTIMAL, VK_IMAGE_USAGE_SAMPLED_BIT}, NULL, &image));
  const VkMemoryDedicatedAllocateInfo own = {VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO, .image = image};
  const VkImportAndroidHardwareBufferInfoANDROID import = {VK_STRUCTURE_TYPE_IMPORT_ANDROID_HARDWARE_BUFFER_INFO_ANDROID, &own, b};
  VkDeviceMemory memory, result_memory;
  NEED(vkAllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &import, all.allocationSize,
      (uint32_t)__builtin_ctz(all.memoryTypeBits)}, NULL, &memory));
  NEED(vkBindImageMemory(device, image, memory, 0));

  VkSamplerYcbcrConversion conversion;
  NEED(vkCreateSamplerYcbcrConversion(device, &(VkSamplerYcbcrConversionCreateInfo){VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_CREATE_INFO, &external,
      VK_FORMAT_UNDEFINED, format.suggestedYcbcrModel, format.suggestedYcbcrRange, format.samplerYcbcrConversionComponents,
      format.suggestedXChromaOffset, format.suggestedYChromaOffset, VK_FILTER_NEAREST}, NULL, &conversion));
  const VkSamplerYcbcrConversionInfo converted = {VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO, .conversion = conversion};
  VkSampler sampler;
  NEED(vkCreateSampler(device, &(VkSamplerCreateInfo){VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO, &converted,
      .addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE, .addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
      .addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE}, NULL, &sampler));
  VkImageView view;
  NEED(vkCreateImageView(device, &(VkImageViewCreateInfo){VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, &converted, 0, image, VK_IMAGE_VIEW_TYPE_2D,
      VK_FORMAT_UNDEFINED, .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}}, NULL, &view));

  VkBuffer result;
  NEED(vkCreateBuffer(device, &(VkBufferCreateInfo){VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = 16, .usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT}, NULL, &result));
  VkMemoryRequirements need;
  vkGetBufferMemoryRequirements(device, result, &need);
  VkPhysicalDeviceMemoryProperties kinds;
  vkGetPhysicalDeviceMemoryProperties(physical, &kinds);
  const VkMemoryPropertyFlags seen = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
  uint32_t type = 0;
  while (type < kinds.memoryTypeCount && !(need.memoryTypeBits >> type & 1 && (kinds.memoryTypes[type].propertyFlags & seen) == seen)) type++;
  NEED(vkAllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, NULL, need.size, type}, NULL, &result_memory));
  NEED(vkBindBufferMemory(device, result, result_memory, 0));

  const VkDescriptorSetLayoutBinding bindings[] = {
      {0, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_COMPUTE_BIT, &sampler}, {1, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT}};
  VkDescriptorSetLayout set_layout;
  NEED(vkCreateDescriptorSetLayout(device, &(VkDescriptorSetLayoutCreateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 2, .pBindings = bindings}, NULL, &set_layout));
  VkPipelineLayout layout;
  NEED(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .setLayoutCount = 1, .pSetLayouts = &set_layout}, NULL, &layout));
  VkShaderModule shader;
  NEED(vkCreateShaderModule(device, &(VkShaderModuleCreateInfo){VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = sizeof corners_comp, .pCode = corners_comp}, NULL, &shader));
  VkPipeline pipeline;
  NEED(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &(VkComputePipelineCreateInfo){VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .layout = layout,
      .stage = {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_COMPUTE_BIT, .module = shader, .pName = "main"}}, NULL, &pipeline));
  /* The conversion can take a descriptor for each plane. */
  const VkDescriptorPoolSize sizes[] = {{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 3}, {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1}};
  VkDescriptorPool pool;
  NEED(vkCreateDescriptorPool(device, &(VkDescriptorPoolCreateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = 1, .poolSizeCount = 2, .pPoolSizes = sizes}, NULL, &pool));
  VkDescriptorSet set;
  NEED(vkAllocateDescriptorSets(device, &(VkDescriptorSetAllocateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, NULL, pool, 1, &set_layout}, &set));
  vkUpdateDescriptorSets(device, 2, (VkWriteDescriptorSet[]){
      {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, NULL, set, 0, 0, 1, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, &(VkDescriptorImageInfo){VK_NULL_HANDLE, view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL}},
      {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, NULL, set, 1, 0, 1, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, NULL, &(VkDescriptorBufferInfo){result, 0, VK_WHOLE_SIZE}}}, 0, NULL);

  VkCommandPool commands;
  NEED(vkCreateCommandPool(device, &(VkCommandPoolCreateInfo){VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO}, NULL, &commands));
  VkCommandBuffer c;
  NEED(vkAllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, NULL, commands, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}, &c));
  NEED(vkBeginCommandBuffer(c, &(VkCommandBufferBeginInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}));
  vkCmdPipelineBarrier(c, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0, NULL, 0, NULL, 1,
      &(VkImageMemoryBarrier){VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, NULL, 0, VK_ACCESS_SHADER_READ_BIT, VK_IMAGE_LAYOUT_UNDEFINED,
          VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_QUEUE_FAMILY_FOREIGN_EXT, 0, image, {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}});
  vkCmdBindPipeline(c, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
  vkCmdBindDescriptorSets(c, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, NULL);
  vkCmdDispatch(c, 1, 1, 1);
  NEED(vkEndCommandBuffer(c));
  NEED(vkQueueSubmit(queue, 1, &(VkSubmitInfo){VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &c}, VK_NULL_HANDLE));
  NEED(vkQueueWaitIdle(queue));

  const uint8_t *colors;
  NEED(vkMapMemory(device, result_memory, 0, VK_WHOLE_SIZE, 0, (void **)&colors));
  for (int i = 0; i < 4; i++) {
    __android_log_print(ANDROID_LOG_INFO, "PICTURES", "format %x, %u in rows of %u, part %d: %d %d %d", kind, desc.width, desc.stride, i, colors[i * 4], colors[i * 4 + 1], colors[i * 4 + 2]);
    for (int n = 0; n < 3; n++)
      if (abs(colors[i * 4 + n] - expected[i][n]) > 4) snprintf(wrong, sizeof wrong, "format %x: wrong color in part %d", kind, i);
  }
  return *wrong ? wrong : NULL;
}

static const char *make(uint32_t kind) {
  AHardwareBuffer *b;
  NEED(AHardwareBuffer_allocate(&(AHardwareBuffer_Desc){WIDTH, HEIGHT, 1, kind,
      AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE | AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN}, &b));
  const char *bad = show(b);
  AHardwareBuffer_release(b);
  return bad;
}

JNIEXPORT jstring JNICALL Java_org_anyos_test_pictures_Main_run(JNIEnv *env, jclass type) {
  const char *bad = start();
  if (!bad) bad = make(YV12);
  if (!bad) bad = make(AHARDWAREBUFFER_FORMAT_Y8Cb8Cr8_420);
  return bad ? (*env)->NewStringUTF(env, bad) : NULL;
}

/* A buffer of the app, whose rows can be longer than it is wide. */
JNIEXPORT jstring JNICALL Java_org_anyos_test_pictures_Main_show(JNIEnv *env, jclass type, jobject buffer) {
  const char *bad = show(AHardwareBuffer_fromHardwareBuffer(env, buffer));
  return bad ? (*env)->NewStringUTF(env, bad) : NULL;
}
