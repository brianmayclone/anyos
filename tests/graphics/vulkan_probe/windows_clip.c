// SPDX-License-Identifier: MIT
// Offscreen companion to windows_d3d11_shaders.c clip. Use the software ICD directly.
#define VK_NO_PROTOTYPES
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdarg.h>
#include <stdlib.h>
#include <vulkan/vulkan_core.h>
#include <string.h>
#include "clip.comp.h"
#include "clip.vert.h"
#include "lines.vert.h"
#include "clip.frag.h"

enum { SIDE = 64 };
static int lines;
static unsigned diagonal_width;
#define FUNCTIONS(F) \
  F(EnumeratePhysicalDevices) F(GetPhysicalDeviceFeatures) F(GetPhysicalDeviceProperties) F(GetPhysicalDeviceQueueFamilyProperties) \
  F(GetPhysicalDeviceMemoryProperties) F(CreateDevice) F(GetDeviceQueue) F(CreateBuffer) F(GetBufferMemoryRequirements) \
  F(AllocateMemory) F(FreeMemory) F(BindBufferMemory) F(MapMemory) F(UnmapMemory) F(DestroyBuffer) \
  F(CreateImage) F(GetImageMemoryRequirements) F(BindImageMemory) F(DestroyImage) F(CreateImageView) F(DestroyImageView) \
  F(CreateRenderPass) F(DestroyRenderPass) F(CreateFramebuffer) F(DestroyFramebuffer) F(CreateShaderModule) F(DestroyShaderModule) \
  F(CreatePipelineLayout) F(DestroyPipelineLayout) F(CreateGraphicsPipelines) F(DestroyPipeline) \
  F(CreateDescriptorSetLayout) F(DestroyDescriptorSetLayout) F(CreateDescriptorPool) F(DestroyDescriptorPool) \
  F(AllocateDescriptorSets) F(UpdateDescriptorSets) F(CreateComputePipelines) F(CmdBindDescriptorSets) F(CmdDispatch) \
  F(CreateCommandPool) F(DestroyCommandPool) F(AllocateCommandBuffers) F(ResetCommandPool) \
  F(BeginCommandBuffer) F(EndCommandBuffer) F(CmdBindPipeline) F(CmdSetScissor) F(CmdBeginRenderPass) \
  F(CmdDraw) F(CmdEndRenderPass) F(CmdCopyImageToBuffer) F(CmdPipelineBarrier) F(CreateFence) F(DestroyFence) \
  F(QueueSubmit) F(WaitForFences) F(ResetFences) F(DestroyDevice) F(DestroyInstance)
#define DECLARE(name) static PFN_vk##name vk##name;
FUNCTIONS(DECLARE)

// Keep each result together on the shared serial console.
static void report(const char *format, ...) {
  char line[512];
  va_list args;
  va_start(args, format);
  int n = vsnprintf(line, sizeof line, format, args);
  va_end(args);
  DWORD written;
  if (n < 0 || (size_t)n >= sizeof line ||
      !WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line, n, &written, NULL) || written != (DWORD)n) exit(2);
}

static void fail(const char *what, int code) {
  report("VKCLIP FAIL %s (%d)\n", what, code);
  exit(2);
}
#define DO(call) do { VkResult r_ = (call); if (r_ != VK_SUCCESS) fail(#call, r_); } while (0)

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

static VkPipelineShaderStageCreateInfo stage(VkShaderStageFlagBits kind, const uint32_t *code, size_t size) {
  VkShaderModule m;
  DO(vkCreateShaderModule(device, &(VkShaderModuleCreateInfo){VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
                                                              .codeSize = size, .pCode = code}, 0, &m));
  return (VkPipelineShaderStageCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = kind,
                                           .module = m, .pName = "main"};
}

static VkPipeline graphics(VkPipelineLayout layout, VkRenderPass pass, VkSampleCountFlagBits samples, VkSampleMask mask) {
  VkPipeline p;
  VkPipelineShaderStageCreateInfo stages[] = {
      lines ? stage(VK_SHADER_STAGE_VERTEX_BIT, lines_vert, sizeof lines_vert)
            : stage(VK_SHADER_STAGE_VERTEX_BIT, clip_vert, sizeof clip_vert),
      stage(VK_SHADER_STAGE_FRAGMENT_BIT, clip_frag, sizeof clip_frag)};
  VkViewport view = {0, 0, SIDE, SIDE, 0, 1};
  VkDynamicState dynamic = VK_DYNAMIC_STATE_SCISSOR;
  VkPipelineColorBlendAttachmentState plain = {.colorWriteMask = 15};
  DO(vkCreateGraphicsPipelines(device, 0, 1, &(VkGraphicsPipelineCreateInfo){
      VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO, .stageCount = 2, .pStages = stages,
      .pVertexInputState = &(VkPipelineVertexInputStateCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO},
      .pInputAssemblyState = &(VkPipelineInputAssemblyStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
          .topology = lines ? VK_PRIMITIVE_TOPOLOGY_LINE_LIST : VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST},
      .pViewportState = &(VkPipelineViewportStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, 0, 0, 1, &view, 1, NULL},
      .pRasterizationState = &(VkPipelineRasterizationStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO, .lineWidth = diagonal_width ? diagonal_width : 1},
      .pMultisampleState = &(VkPipelineMultisampleStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO, .rasterizationSamples = samples, .pSampleMask = &mask},
      .pColorBlendState = &(VkPipelineColorBlendStateCreateInfo){
          VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO, .attachmentCount = 1, .pAttachments = &plain},
      .pDynamicState = &(VkPipelineDynamicStateCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO,
          .dynamicStateCount = 1, .pDynamicStates = &dynamic},
      .layout = layout, .renderPass = pass}, 0, &p));
  for (int i = 0; i < 2; ++i) vkDestroyShaderModule(device, stages[i].module, NULL);
  return p;
}

// The default sweep clips from the left. Also exercise the upper edge
// and all four sides of a rectangle with odd boundaries.
enum sweep { LEFT_EDGE, TOP_EDGE, BOX };
static enum sweep sweep;

static int inside(int x, int y, int edge) {
  if (sweep == TOP_EDGE) return y >= edge;
  if (sweep == BOX) return x >= edge && x < edge + 32 && y >= edge && y < edge + 32;
  return x >= edge;
}

static int check(const uint32_t *pixels, unsigned samples, unsigned mask, int edge) {
  int covered = 0, wrong = 0, left = 0;
  unsigned first = 0;
  for (unsigned i = 0; i < samples; i++) covered += (mask >> i) & 1;
  for (int y = 0; y < SIDE; y++) {
    for (int x = 0; x < SIDE; x++) {
      uint32_t p = pixels[y * SIDE + x];
      int green = inside(x, y, edge) ? 1020 * covered / (int)samples : 0;
      int r = p & 255, g = (p >> 8) & 255;
      if (p >> 16 == 0xff00 && abs(4 * g - green) < 4 && abs(4 * r - (1020 - green)) < 4) continue;
      if (!wrong) first = p;
      wrong++;
      left += x == edge - 1;
    }
  }
  report("VKCLIP samples=%u mask=%u edge=%d wrong=%d left=%d first=%08x\n",
         samples, mask, edge, wrong, left, first);
  return wrong;
}

struct reader {
  VkDescriptorSetLayout slots;
  VkDescriptorPool pool;
  VkDescriptorSet set;
  VkPipelineLayout layout;
  VkPipeline pipeline;
};

static struct reader create_reader(VkImageView view, VkBuffer output) {
  struct reader r;
  VkDescriptorSetLayoutBinding bindings[] = {
      {0, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, 1, VK_SHADER_STAGE_COMPUTE_BIT},
      {1, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT}};
  DO(vkCreateDescriptorSetLayout(device, &(VkDescriptorSetLayoutCreateInfo){
      VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 2, .pBindings = bindings}, NULL, &r.slots));
  VkDescriptorPoolSize sizes[] = {{VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, 1}, {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1}};
  DO(vkCreateDescriptorPool(device, &(VkDescriptorPoolCreateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
      .maxSets = 1, .poolSizeCount = 2, .pPoolSizes = sizes}, NULL, &r.pool));
  DO(vkAllocateDescriptorSets(device, &(VkDescriptorSetAllocateInfo){VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
      NULL, r.pool, 1, &r.slots}, &r.set));
  VkWriteDescriptorSet writes[] = {
      {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = r.set, .dstBinding = 0, .descriptorCount = 1,
       .descriptorType = VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE,
       .pImageInfo = &(VkDescriptorImageInfo){VK_NULL_HANDLE, view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL}},
      {VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = r.set, .dstBinding = 1, .descriptorCount = 1,
       .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
       .pBufferInfo = &(VkDescriptorBufferInfo){output, 0, VK_WHOLE_SIZE}}};
  vkUpdateDescriptorSets(device, 2, writes, 0, NULL);
  DO(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
      .setLayoutCount = 1, .pSetLayouts = &r.slots}, NULL, &r.layout));
  VkPipelineShaderStageCreateInfo shader = stage(VK_SHADER_STAGE_COMPUTE_BIT, clip_comp, sizeof clip_comp);
  DO(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &(VkComputePipelineCreateInfo){
      VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .stage = shader, .layout = r.layout}, NULL, &r.pipeline));
  vkDestroyShaderModule(device, shader.module, NULL);
  return r;
}

// The scissor must preserve the unclipped line coverage inside the rectangle.
// Use a full-mask reference, independent of the mask under test.
static uint32_t reference[SIDE * SIDE * 4];

static void save_reference(const uint32_t *pixels) {
  unsigned green[4] = {0};
  memcpy(reference, pixels, sizeof reference);
  for (unsigned i = 0; i < ARRAYSIZE(reference); ++i) {
    if (reference[i] == 0xff00ff00) green[i % 4]++;
    else if (reference[i] != 0xff0000ff) fail("reference color", i);
  }
  report("VKRAW width=%u green=%u/%u/%u/%u\n", diagonal_width, green[0], green[1], green[2], green[3]);
  for (int i = 0; i < 4; ++i)
    if (!green[i] || green[i] == SIDE * SIDE) fail("reference coverage", i);
}

static int check_samples(const uint32_t *pixels, unsigned mask, int edge) {
  int wrong[4] = {0}, bad_pixels = 0, left = 0, unexpected = 0;
  for (int y = 0; y < SIDE; y++) {
    for (int x = 0; x < SIDE; x++) {
      int bad = 0;
      for (int i = 0; i < 4; i++) {
        uint32_t p = pixels[4 * (y * SIDE + x) + i];
        uint32_t color = diagonal_width ? reference[4 * (y * SIDE + x) + i] : 0xff00ff00;
        uint32_t expected = inside(x, y, edge) && (mask & (1u << i)) ? color : 0xff0000ff;
        if (p == expected) continue;
        wrong[i]++;
        bad = 1;
        unexpected += p != 0xff00ff00;
      }
      bad_pixels += bad;
      left += bad && x == edge - 1;
    }
  }
  report("VKRAW mask=%u edge=%d pixels=%d left=%d samples=%d/%d/%d/%d nonGreenErrors=%d\n",
         mask, edge, bad_pixels, left, wrong[0], wrong[1], wrong[2], wrong[3], unexpected);
  return bad_pixels;
}

static int draw(VkQueue queue, uint32_t family, VkSampleCountFlagBits samples, int raw) {
  const VkFormat format = VK_FORMAT_R8G8B8A8_UNORM;
  const uint32_t count = raw || samples == 1 ? 1 : 2;
  VkImage images[2];
  VkImageView views[2];
  VkDeviceMemory allocations[2];
  VkAttachmentDescription targets[2];
  VkMemoryRequirements need;
  for (uint32_t i = 0; i < count; i++) {
    VkSampleCountFlagBits n = i ? VK_SAMPLE_COUNT_1_BIT : samples;
    DO(vkCreateImage(device, &(VkImageCreateInfo){VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, .imageType = VK_IMAGE_TYPE_2D,
        .format = format, .extent = {SIDE, SIDE, 1}, .mipLevels = 1, .arrayLayers = 1, .samples = n,
        .usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | (raw ? VK_IMAGE_USAGE_SAMPLED_BIT :
                 n == 1 ? VK_IMAGE_USAGE_TRANSFER_SRC_BIT : 0)}, NULL, &images[i]));
    vkGetImageMemoryRequirements(device, images[i], &need);
    allocations[i] = memory(need, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    DO(vkBindImageMemory(device, images[i], allocations[i], 0));
    DO(vkCreateImageView(device, &(VkImageViewCreateInfo){VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .image = images[i],
        .viewType = VK_IMAGE_VIEW_TYPE_2D, .format = format,
        .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}}, NULL, &views[i]));
    targets[i] = (VkAttachmentDescription){.format = format, .samples = n,
        .loadOp = i ? VK_ATTACHMENT_LOAD_OP_DONT_CARE : VK_ATTACHMENT_LOAD_OP_CLEAR,
        .storeOp = VK_ATTACHMENT_STORE_OP_STORE, .stencilLoadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE,
        .stencilStoreOp = VK_ATTACHMENT_STORE_OP_DONT_CARE,
        .finalLayout = raw ? VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL :
                       n == 1 ? VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL : VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
  }
  VkAttachmentReference resolve = {1, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
  VkAttachmentReference color = {0, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
  VkSubpassDependency then = {0, VK_SUBPASS_EXTERNAL, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
      raw ? VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT : VK_PIPELINE_STAGE_TRANSFER_BIT,
      VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, raw ? VK_ACCESS_SHADER_READ_BIT : VK_ACCESS_TRANSFER_READ_BIT};
  VkRenderPass pass;
  DO(vkCreateRenderPass(device, &(VkRenderPassCreateInfo){VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO, .attachmentCount = count,
      .pAttachments = targets, .subpassCount = 1, .pSubpasses = &(VkSubpassDescription){.colorAttachmentCount = 1,
      .pColorAttachments = &color, .pResolveAttachments = count == 2 ? &resolve : NULL}, .dependencyCount = 1, .pDependencies = &then}, 0, &pass));
  VkFramebuffer frame;
  DO(vkCreateFramebuffer(device, &(VkFramebufferCreateInfo){VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO, .renderPass = pass,
      .attachmentCount = count, .pAttachments = views, .width = SIDE, .height = SIDE, .layers = 1}, 0, &frame));

  VkPipelineLayout layout;
  DO(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO}, NULL, &layout));
  VkBuffer picture;
  DO(vkCreateBuffer(device, &(VkBufferCreateInfo){VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
      .size = SIDE * SIDE * (raw ? 16 : 4),
      .usage = raw ? VK_BUFFER_USAGE_STORAGE_BUFFER_BIT : VK_BUFFER_USAGE_TRANSFER_DST_BIT}, NULL, &picture));
  vkGetBufferMemoryRequirements(device, picture, &need);
  VkDeviceMemory host = memory(need, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
  DO(vkBindBufferMemory(device, picture, host, 0));
  void *pixels;
  DO(vkMapMemory(device, host, 0, VK_WHOLE_SIZE, 0, &pixels));
  struct reader reader = {0};
  if (raw) reader = create_reader(views[0], picture);
  VkCommandPool commands;
  VkCommandBuffer list;
  DO(vkCreateCommandPool(device, &(VkCommandPoolCreateInfo){VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, .queueFamilyIndex = family}, 0, &commands));
  DO(vkAllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, 0, commands,
      VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}, &list));
  VkFence done;
  DO(vkCreateFence(device, &(VkFenceCreateInfo){VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}, NULL, &done));
  const unsigned masks[] = {1, 2, 4, 8, 5, 7, 15};
  const int edges[] = {0, 32, 48};
  const int boxes[] = {1, 17, 31};
  const int *starts = sweep == BOX ? boxes : edges;
  int wrong = 0;
  unsigned mask_count = samples == 1 ? 1 : ARRAYSIZE(masks);
  for (unsigned i = 0; i < mask_count + !!diagonal_width; ++i) {
    int baseline = diagonal_width && i == 0;
    unsigned mask = baseline ? 15 : masks[i - !!diagonal_width];
    VkPipeline pipeline = graphics(layout, pass, samples, mask);
    unsigned cases = sweep == BOX ? ARRAYSIZE(boxes) : ARRAYSIZE(edges);
    if (baseline) cases = 1;
    for (unsigned j = 0; j < cases; ++j) {
      int edge = starts[j];
      VkRect2D clip = {{edge, 0}, {SIDE - edge, SIDE}};
      if (sweep == TOP_EDGE) clip = (VkRect2D){{0, edge}, {SIDE, SIDE - edge}};
      if (sweep == BOX) clip = (VkRect2D){{edge, edge}, {32, 32}};
      if (baseline) clip = (VkRect2D){{0, 0}, {SIDE, SIDE}};
      DO(vkBeginCommandBuffer(list, &(VkCommandBufferBeginInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}));
      vkCmdBeginRenderPass(list, &(VkRenderPassBeginInfo){VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO, 0, pass, frame,
          {{0, 0}, {SIDE, SIDE}}, 1, &(VkClearValue){{{1, 0, 0, 1}}}}, VK_SUBPASS_CONTENTS_INLINE);
      vkCmdBindPipeline(list, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
      vkCmdSetScissor(list, 0, 1, &clip);
      if (diagonal_width) vkCmdDraw(list, 4, 1, 0, 2);
      else vkCmdDraw(list, lines ? 2 * SIDE : 3, 1, 0, lines && sweep == TOP_EDGE);
      vkCmdEndRenderPass(list);
      if (raw) {
        vkCmdBindPipeline(list, VK_PIPELINE_BIND_POINT_COMPUTE, reader.pipeline);
        vkCmdBindDescriptorSets(list, VK_PIPELINE_BIND_POINT_COMPUTE, reader.layout, 0, 1, &reader.set, 0, NULL);
        vkCmdDispatch(list, SIDE / 8, SIDE / 8, 1);
      } else {
        vkCmdCopyImageToBuffer(list, images[count - 1], VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, picture, 1, &(VkBufferImageCopy){
            .imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, .imageExtent = {SIDE, SIDE, 1}});
      }
      vkCmdPipelineBarrier(list, raw ? VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT : VK_PIPELINE_STAGE_TRANSFER_BIT,
          VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &(VkMemoryBarrier){VK_STRUCTURE_TYPE_MEMORY_BARRIER, NULL,
          raw ? VK_ACCESS_SHADER_WRITE_BIT : VK_ACCESS_TRANSFER_WRITE_BIT, VK_ACCESS_HOST_READ_BIT}, 0, NULL, 0, NULL);
      DO(vkEndCommandBuffer(list));
      DO(vkQueueSubmit(queue, 1, &(VkSubmitInfo){VK_STRUCTURE_TYPE_SUBMIT_INFO,
          .commandBufferCount = 1, .pCommandBuffers = &list}, done));
      DO(vkWaitForFences(device, 1, &done, VK_TRUE, 5000000000ull));
      if (baseline) save_reference(pixels);
      else wrong += raw ? check_samples(pixels, mask, edge) : check(pixels, samples, mask, edge);
      DO(vkResetFences(device, 1, &done));
      DO(vkResetCommandPool(device, commands, 0));
    }
    vkDestroyPipeline(device, pipeline, NULL);
  }
  vkDestroyFence(device, done, NULL);
  vkDestroyCommandPool(device, commands, NULL);
  if (raw) {
    vkDestroyPipeline(device, reader.pipeline, NULL);
    vkDestroyPipelineLayout(device, reader.layout, NULL);
    vkDestroyDescriptorPool(device, reader.pool, NULL);
    vkDestroyDescriptorSetLayout(device, reader.slots, NULL);
  }
  vkUnmapMemory(device, host);
  vkDestroyBuffer(device, picture, NULL);
  vkFreeMemory(device, host, NULL);
  vkDestroyPipelineLayout(device, layout, NULL);
  vkDestroyFramebuffer(device, frame, NULL);
  vkDestroyRenderPass(device, pass, NULL);
  for (uint32_t i = 0; i < count; i++) {
    vkDestroyImageView(device, views[i], NULL);
    vkDestroyImage(device, images[i], NULL);
    vkFreeMemory(device, allocations[i], NULL);
  }
  return wrong;
}

int main(int argc, char **argv) {
  int raw = argc > 1 && !strcmp(argv[1], "raw");
  int arg = 1 + raw;
  if (raw && argc > arg && (!strcmp(argv[arg], "diagonal") || !strcmp(argv[arg], "wide"))) {
    lines = 1;
    diagonal_width = !strcmp(argv[arg++], "wide") ? 4 : 1;
  } else if (argc > arg && !strcmp(argv[arg], "lines")) {
    lines = 1;
    arg++;
    report("VKCLIP lines\n");
  }
  if (argc > arg) {
    if (argc != arg + 1) return 2;
    if (!strcmp(argv[arg], "top")) sweep = TOP_EDGE;
    else if (!strcmp(argv[arg], "box")) sweep = BOX;
    else return 2;
    report("VKCLIP sweep=%s\n", argv[arg]);
  }
#ifdef _WIN64
  HMODULE dll = LoadLibraryW(L"C:\\Windows\\System32\\wxe-vulkan.dll");
#else
  HMODULE dll = LoadLibraryW(L"C:\\Windows\\SysWOW64\\wxe-vulkan.dll");
#endif
  if (!dll) fail("software ICD", GetLastError());
  PFN_vkGetInstanceProcAddr vk_icdGetInstanceProcAddr = (void *)GetProcAddress(dll, "vk_icdGetInstanceProcAddr");
  if (!vk_icdGetInstanceProcAddr) fail("ICD entry", GetLastError());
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
  report("VKCLIP device \"%s\" Vulkan %u.%u type %d\n", about.deviceName, VK_API_VERSION_MAJOR(about.apiVersion),
         VK_API_VERSION_MINOR(about.apiVersion), about.deviceType);

  VkQueueFamilyProperties families[16];
  uint32_t family = 0;
  n = 16;
  vkGetPhysicalDeviceQueueFamilyProperties(card, &n, families);
  VkQueueFlags required = VK_QUEUE_GRAPHICS_BIT | (raw ? VK_QUEUE_COMPUTE_BIT : 0);
  while (family < n && (families[family].queueFlags & required) != required) family++;
  if (family == n) fail("no queue for drawing", 0);
  VkPhysicalDeviceFeatures enabled = {0};
  if (diagonal_width > 1) {
    VkPhysicalDeviceFeatures supported;
    vkGetPhysicalDeviceFeatures(card, &supported);
    if (!supported.wideLines || about.limits.lineWidthRange[1] < diagonal_width)
      fail("wide lines unavailable", diagonal_width);
    enabled.wideLines = VK_TRUE;
  }
  float first = 1;
  DO(vkCreateDevice(card, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
      .pEnabledFeatures = &enabled, .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
          .queueFamilyIndex = family, .queueCount = 1, .pQueuePriorities = &first}}, 0, &device));
  VkQueue queue;
  vkGetDeviceQueue(device, family, 0, &queue);
  int wrong = raw ? 0 : draw(queue, family, VK_SAMPLE_COUNT_1_BIT, 0);
  wrong += draw(queue, family, VK_SAMPLE_COUNT_4_BIT, raw);
  vkDestroyDevice(device, NULL);
  vkDestroyInstance(instance, NULL);
  if (raw) report("VKRAW wrong=%d of 86016 pixels\n", wrong);
  else report("VKCLIP wrong=%d of 98304\n", wrong);
  return wrong ? 1 : 0;
}
