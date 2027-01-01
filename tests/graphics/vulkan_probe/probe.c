/* Compute and draw through Vulkan, then check every number and pixel.
 *
 * Linked with one Vulkan driver instead of a loader, so the result says
 * something about that driver. "PROBE PASS" is the last line of a good run.
 * Usage: probe [rounds], each round computes and draws once more.
 * A program that loses the device gives up everything and starts again. */
#define VK_NO_PROTOTYPES
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <vulkan/vulkan_core.h>

#include "square.comp.h"
#include "triangle.frag.h"
#include "triangle.vert.h"

enum { COUNT = 4096, SIDE = 256 };

PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance, const char *);

#define FUNCTIONS(F) \
  F(EnumeratePhysicalDevices) F(GetPhysicalDeviceProperties) F(GetPhysicalDeviceQueueFamilyProperties) \
  F(GetPhysicalDeviceMemoryProperties) F(CreateDevice) F(GetDeviceQueue) F(CreateBuffer) F(GetBufferMemoryRequirements) \
  F(AllocateMemory) F(FreeMemory) F(BindBufferMemory) F(MapMemory) F(CreateImage) F(GetImageMemoryRequirements) F(BindImageMemory) \
  F(CreateImageView) F(CreateRenderPass) F(CreateFramebuffer) F(CreateShaderModule) F(CreateDescriptorSetLayout) \
  F(CreatePipelineLayout) F(CreateComputePipelines) F(CreateGraphicsPipelines) F(CreateDescriptorPool) \
  F(AllocateDescriptorSets) F(UpdateDescriptorSets) F(CreateCommandPool) F(AllocateCommandBuffers) \
  F(BeginCommandBuffer) F(EndCommandBuffer) F(CmdBindPipeline) F(CmdBindDescriptorSets) F(CmdDispatch) \
  F(CmdBeginRenderPass) F(CmdDraw) F(CmdEndRenderPass) F(CmdCopyImageToBuffer) F(CmdPipelineBarrier) F(CreateFence) \
  F(QueueSubmit) F(WaitForFences) F(ResetFences) F(DeviceWaitIdle) F(DestroyDevice) F(DestroyInstance)
#define DECLARE(name) static PFN_vk##name vk##name;
FUNCTIONS(DECLARE)

static void fail(const char *what, int code) {
  printf("PROBE FAIL %s (%d)\n", what, code);
  exit(1);
}
static jmp_buf again;
#define DO(call) do { VkResult r_ = (call); if (r_ == VK_ERROR_DEVICE_LOST) longjmp(again, 1); \
  if (r_ != VK_SUCCESS) fail(#call, r_); } while (0)

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static VkInstance instance;
static VkPhysicalDevice card;
static VkDevice device;

static uint32_t memory_type(uint32_t allowed, VkMemoryPropertyFlags wanted) {
  VkPhysicalDeviceMemoryProperties all;
  vkGetPhysicalDeviceMemoryProperties(card, &all);
  for (uint32_t i = 0; i < all.memoryTypeCount; i++)
    if (allowed >> i & 1 && (all.memoryTypes[i].propertyFlags & wanted) == wanted) return i;
  fail("memory type", wanted);
  return 0;
}

static VkDeviceMemory memory(VkMemoryRequirements need, VkMemoryPropertyFlags wanted) {
  VkDeviceMemory m;
  DO(vkAllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, 0, need.size,
                                                      memory_type(need.memoryTypeBits, wanted)}, 0, &m));
  return m;
}

/* A buffer that the program can read and write directly. */
static VkBuffer buffer(VkDeviceSize size, VkBufferUsageFlags usage, uint32_t **at) {
  VkBuffer b;
  VkMemoryRequirements need;
  DO(vkCreateBuffer(device, &(VkBufferCreateInfo){VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = size, .usage = usage}, 0, &b));
  vkGetBufferMemoryRequirements(device, b, &need);
  VkDeviceMemory m = memory(need, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
  DO(vkBindBufferMemory(device, b, m, 0));
  DO(vkMapMemory(device, m, 0, VK_WHOLE_SIZE, 0, (void **)at));
  return b;
}

static VkPipelineShaderStageCreateInfo stage(VkShaderStageFlagBits kind, const uint32_t *code, size_t size) {
  VkShaderModule m;
  DO(vkCreateShaderModule(device, &(VkShaderModuleCreateInfo){VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
                                                              .codeSize = size, .pCode = code}, 0, &m));
  return (VkPipelineShaderStageCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = kind,
                                           .module = m, .pName = "main"};
}

static VkPipeline triangle(VkPipelineLayout layout, VkRenderPass pass) {
  VkPipeline p;
  VkPipelineShaderStageCreateInfo stages[] = {
      stage(VK_SHADER_STAGE_VERTEX_BIT, triangle_vert, sizeof triangle_vert),
      stage(VK_SHADER_STAGE_FRAGMENT_BIT, triangle_frag, sizeof triangle_frag)};
  VkViewport view = {0, 0, SIDE, SIDE, 0, 1};
  VkRect2D all = {{0, 0}, {SIDE, SIDE}};
  VkPipelineColorBlendAttachmentState plain = {.colorWriteMask = 15};
  DO(vkCreateGraphicsPipelines(device, 0, 1, &(VkGraphicsPipelineCreateInfo){
      VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO, .stageCount = 2, .pStages = stages,
      .pVertexInputState = &(VkPipelineVertexInputStateCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO},
      .pInputAssemblyState = &(VkPipelineInputAssemblyStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO, .topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST},
      .pViewportState = &(VkPipelineViewportStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, 0, 0, 1, &view, 1, &all},
      .pRasterizationState = &(VkPipelineRasterizationStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO, .lineWidth = 1},
      .pMultisampleState = &(VkPipelineMultisampleStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO, .rasterizationSamples = 1},
      .pColorBlendState = &(VkPipelineColorBlendStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO, .attachmentCount = 1, .pAttachments = &plain},
      .layout = layout, .renderPass = pass}, 0, &p));
  return p;
}

static int close_to(uint32_t have, double want) { return abs((int)have - (int)(want * 255 + .5)) <= 1; }

/* Many pieces of memory after each other, which only fit if they go back at
 * once, and then more at the same time than programs could once have. */
static void pieces(int count, int most) {
  if (most > 1000) most = 1000;
  enum { BIG = 4 << 20, SMALL = 64 << 10, HELD = 1000, PAGE = 4096 };
  const VkMemoryPropertyFlags wanted = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
  static VkDeviceMemory held[HELD];
  static uint32_t *at[HELD];
  double from = now();
  for (int i = 0; i < count; i++) {
    uint32_t *words;
    VkDeviceMemory m = memory((VkMemoryRequirements){BIG, PAGE, ~0u}, wanted);
    DO(vkMapMemory(device, m, 0, VK_WHOLE_SIZE, 0, (void **)&words));
    for (int p = 0; p < BIG / 4; p += PAGE / 4) {
      if (words[p]) fail("memory of somebody else", i);
      words[p] = i + 1;
    }
    vkFreeMemory(device, m, 0);
  }
  printf("PROBE %d pieces of 4 MiB after each other, %.2f ms each\n", count, (now() - from) / count);
  for (int i = 0; i < most; i++) {
    held[i] = memory((VkMemoryRequirements){SMALL, PAGE, ~0u}, wanted);
    DO(vkMapMemory(device, held[i], 0, VK_WHOLE_SIZE, 0, (void **)&at[i]));
    at[i][0] = at[i][SMALL / 4 - 1] = i;
  }
  for (int i = 0; i < most; i++) {
    if (at[i][0] != (uint32_t)i || at[i][SMALL / 4 - 1] != (uint32_t)i) fail("pieces are mixed up", i);
    vkFreeMemory(device, held[i], 0);
  }
  printf("PROBE %d pieces at once\n", most);
}

/* As much as the card gives one program at once, up to so many MiB. */
static void hold(int most) {
  enum { BLOCK = 64, WORDS = (BLOCK << 20) / 4 };
  const VkMemoryPropertyFlags wanted = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
  static VkDeviceMemory held[256];
  static uint32_t *at[256];
  int n = 0;
  VkResult result = VK_SUCCESS;
  while (n < 256 && (n + 1) * BLOCK <= most) {
    result = vkAllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, 0, (VkDeviceSize)BLOCK << 20,
                                                              memory_type(~0u, wanted)}, 0, &held[n]);
    if (result) break;
    result = vkMapMemory(device, held[n], 0, VK_WHOLE_SIZE, 0, (void **)&at[n]);
    if (result) {
      vkFreeMemory(device, held[n], 0);
      break;
    }
    at[n][0] = at[n][WORDS - 1] = n + 1;
    n++;
  }
  for (int i = 0; i < n; i++) {
    if (at[i][0] != (uint32_t)i + 1 || at[i][WORDS - 1] != (uint32_t)i + 1) fail("large blocks are mixed up", i);
    vkFreeMemory(device, held[i], 0);
  }
  printf("PROBE %d MiB held at once, then result %d\n", n * BLOCK, result);
}

int main(int argc, char **argv) {
  setvbuf(stdout, 0, _IOLBF, 0);
  int rounds = argc > 1 ? atoi(argv[1]) : 1;
  static int losses;
  if (setjmp(again)) {
    printf("PROBE device lost, opening it again\n");
    if (++losses > 5) fail("too many losses", losses);
    if (device) vkDestroyDevice(device, 0);
    if (instance) vkDestroyInstance(instance, 0);
    device = 0;
    instance = 0;
  }
  double start = now();
  PFN_vkCreateInstance create = (PFN_vkCreateInstance)vk_icdGetInstanceProcAddr(0, "vkCreateInstance");
  if (!create) fail("vkCreateInstance", 0);
  DO(create(&(VkInstanceCreateInfo){VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
      .pApplicationInfo = &(VkApplicationInfo){VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1}}, 0, &instance));
#define LOAD(name) if (!(vk##name = (PFN_vk##name)vk_icdGetInstanceProcAddr(instance, "vk" #name))) fail("vk" #name, 0);
  FUNCTIONS(LOAD)

  uint32_t n = 1;
  VkResult found = vkEnumeratePhysicalDevices(instance, &n, &card);
  if (found < 0 || !n) fail("no device", found);
  VkPhysicalDeviceProperties about;
  vkGetPhysicalDeviceProperties(card, &about);
  printf("PROBE device \"%s\" Vulkan %u.%u type %d\n", about.deviceName, VK_API_VERSION_MAJOR(about.apiVersion),
         VK_API_VERSION_MINOR(about.apiVersion), about.deviceType);

  VkQueueFamilyProperties families[16];
  uint32_t family = 0;
  n = 16;
  vkGetPhysicalDeviceQueueFamilyProperties(card, &n, families);
  while (family < n && (families[family].queueFlags & 3) != 3) family++;
  if (family == n) fail("no queue for drawing and computing", 0);
  float first = 1;
  DO(vkCreateDevice(card, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
      .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
          .queueFamilyIndex = family, .queueCount = 1, .pQueuePriorities = &first}}, 0, &device));
  VkQueue queue;
  vkGetDeviceQueue(device, family, 0, &queue);

  uint32_t *numbers, *pixels;
  VkBuffer data = buffer(COUNT * 4, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT, &numbers);
  VkBuffer picture = buffer(SIDE * SIDE * 4, VK_BUFFER_USAGE_TRANSFER_DST_BIT, &pixels);

  VkImage image;
  VkMemoryRequirements need;
  DO(vkCreateImage(device, &(VkImageCreateInfo){VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, .imageType = VK_IMAGE_TYPE_2D,
      .format = VK_FORMAT_R8G8B8A8_UNORM, .extent = {SIDE, SIDE, 1}, .mipLevels = 1, .arrayLayers = 1, .samples = 1,
      .usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT}, 0, &image));
  vkGetImageMemoryRequirements(device, image, &need);
  DO(vkBindImageMemory(device, image, memory(need, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT), 0));
  VkImageView view;
  DO(vkCreateImageView(device, &(VkImageViewCreateInfo){VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .image = image,
      .viewType = VK_IMAGE_VIEW_TYPE_2D, .format = VK_FORMAT_R8G8B8A8_UNORM,
      .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}}, 0, &view));

  VkAttachmentDescription target = {.format = VK_FORMAT_R8G8B8A8_UNORM, .samples = 1, .loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR,
      .storeOp = VK_ATTACHMENT_STORE_OP_STORE, .stencilLoadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE,
      .stencilStoreOp = VK_ATTACHMENT_STORE_OP_DONT_CARE, .finalLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL};
  VkAttachmentReference color = {0, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
  VkSubpassDependency then = {0, VK_SUBPASS_EXTERNAL, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
      VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT};
  VkRenderPass pass;
  DO(vkCreateRenderPass(device, &(VkRenderPassCreateInfo){VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO, .attachmentCount = 1,
      .pAttachments = &target, .subpassCount = 1, .pSubpasses = &(VkSubpassDescription){.colorAttachmentCount = 1,
      .pColorAttachments = &color}, .dependencyCount = 1, .pDependencies = &then}, 0, &pass));
  VkFramebuffer frame;
  DO(vkCreateFramebuffer(device, &(VkFramebufferCreateInfo){VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO, .renderPass = pass,
      .attachmentCount = 1, .pAttachments = &view, .width = SIDE, .height = SIDE, .layers = 1}, 0, &frame));

  VkDescriptorSetLayout slots;
  DO(vkCreateDescriptorSetLayout(device, &(VkDescriptorSetLayoutCreateInfo){
      VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 1, .pBindings = &(VkDescriptorSetLayoutBinding){
      0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT}}, 0, &slots));
  VkPipelineLayout layout;
  DO(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
      .setLayoutCount = 1, .pSetLayouts = &slots}, 0, &layout));
  VkPipeline square, draw = triangle(layout, pass);
  DO(vkCreateComputePipelines(device, 0, 1, &(VkComputePipelineCreateInfo){VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
      .stage = stage(VK_SHADER_STAGE_COMPUTE_BIT, square_comp, sizeof square_comp), .layout = layout}, 0, &square));
  VkDescriptorPool pool;
  DO(vkCreateDescriptorPool(device, &(VkDescriptorPoolCreateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = 1,
      .poolSizeCount = 1, .pPoolSizes = &(VkDescriptorPoolSize){VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1}}, 0, &pool));
  VkDescriptorSet set;
  DO(vkAllocateDescriptorSets(device, &(VkDescriptorSetAllocateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, 0, pool, 1, &slots}, &set));
  vkUpdateDescriptorSets(device, 1, &(VkWriteDescriptorSet){VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = set,
      .descriptorCount = 1, .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
      .pBufferInfo = &(VkDescriptorBufferInfo){data, 0, VK_WHOLE_SIZE}}, 0, 0);

  VkCommandPool commands;
  VkCommandBuffer list;
  DO(vkCreateCommandPool(device, &(VkCommandPoolCreateInfo){VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, .queueFamilyIndex = family}, 0, &commands));
  DO(vkAllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, 0, commands,
      VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}, &list));
  DO(vkBeginCommandBuffer(list, &(VkCommandBufferBeginInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}));
  vkCmdBindPipeline(list, VK_PIPELINE_BIND_POINT_COMPUTE, square);
  vkCmdBindDescriptorSets(list, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, 0);
  vkCmdDispatch(list, COUNT / 64, 1, 1);
  vkCmdBeginRenderPass(list, &(VkRenderPassBeginInfo){VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO, 0, pass, frame,
      {{0, 0}, {SIDE, SIDE}}, 1, &(VkClearValue){{{0, 0, 0, 1}}}}, VK_SUBPASS_CONTENTS_INLINE);
  vkCmdBindPipeline(list, VK_PIPELINE_BIND_POINT_GRAPHICS, draw);
  vkCmdDraw(list, 3, 1, 0, 0);
  vkCmdEndRenderPass(list);
  vkCmdCopyImageToBuffer(list, image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, picture, 1, &(VkBufferImageCopy){
      .imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, .imageExtent = {SIDE, SIDE, 1}});
  vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 1,
      &(VkMemoryBarrier){VK_STRUCTURE_TYPE_MEMORY_BARRIER, 0, VK_ACCESS_SHADER_WRITE_BIT | VK_ACCESS_TRANSFER_WRITE_BIT,
      VK_ACCESS_HOST_READ_BIT}, 0, 0, 0, 0);
  DO(vkEndCommandBuffer(list));
  VkFence done;
  DO(vkCreateFence(device, &(VkFenceCreateInfo){VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}, 0, &done));
  printf("PROBE ready after %.0f ms\n", now() - start);

  double busy = 0;
  for (int round = 0; round < rounds; round++) {
    for (uint32_t i = 0; i < COUNT; i++) numbers[i] = i + round;
    memset(pixels, 0x55, SIDE * SIDE * 4);
    double from = now();
    DO(vkQueueSubmit(queue, 1, &(VkSubmitInfo){VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &list}, done));
    DO(vkWaitForFences(device, 1, &done, 1, 5000000000ull));
    busy += now() - from;
    DO(vkResetFences(device, 1, &done));
    for (uint32_t i = 0; i < COUNT; i++) {
      uint32_t v = i + round;
      if (numbers[i] != v * v + 1) fail("wrong number at", i);
    }
    for (uint32_t y = 0; y < SIDE; y++)
      for (uint32_t x = 0; x < SIDE; x++) {
        uint32_t p = pixels[y * SIDE + x];
        if (x == y) continue; /* the edge itself may go either way */
        int good = x > y ? p == 0xff000000 : close_to(p & 255, (x + .5) / SIDE) && close_to(p >> 8 & 255, (y + .5) / SIDE) && p >> 16 == 0xffff;
        if (!good) { printf("PROBE pixel %u,%u is %08x\n", x, y, p); fail("wrong picture in round", round); }
      }
  }
  printf("PROBE %d rounds, %.3f ms each\n", rounds, busy / rounds);

  /* Empty work shows what the way to the driver and back costs. */
  double from = now();
  for (int i = 0; i < 2000; i++) {
    DO(vkQueueSubmit(queue, 0, 0, done));
    DO(vkWaitForFences(device, 1, &done, 1, 5000000000ull));
    DO(vkResetFences(device, 1, &done));
  }
  printf("PROBE empty work and back %.1f us\n", (now() - from) / 2);
  if (argc > 2) pieces(atoi(argv[2]), argc > 3 ? atoi(argv[3]) : 1000);
  if (argc > 4) hold(atoi(argv[4]));
  puts("PROBE all numbers and pixels are right, now it ends");
  double end = now();
  DO(vkDeviceWaitIdle(device));
  vkDestroyDevice(device, 0);
  vkDestroyInstance(instance, 0);
  printf("PROBE ended after %.0f ms\n", now() - end);
  /* A driver may wait for ever, and go on only once the card is taken away. */
  if (now() - end > 5000) fail("its end took too long, ms", now() - end);
  puts(losses ? "PROBE PASS after a loss" : "PROBE PASS");
  return 0;
}
