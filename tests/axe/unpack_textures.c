/* The shaders that unpack the textures of phones against the decoders of Mesa.
 *
 * Fills blocks with random bits, lets a Vulkan device unpack them and compares
 * every texel. Built and started by unpack_textures.sh.
 */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <vulkan/vulkan.h>

#include "main/texcompress_astc.h"
#include "main/texcompress_etc.h"
#include "util/texcompress_astc_luts_wrap.h"

/* What the decoder of ASTC asks Mesa's table of formats. */
static uint32_t block_width, block_height;
bool _mesa_is_format_astc_2d(mesa_format format) { return true; }
/* Texels of 8 bits are rounded like sRGB, only then the results are the same. */
bool _mesa_is_format_srgb(mesa_format format) { return true; }
void _mesa_get_format_block_size(mesa_format format, unsigned *w, unsigned *h)
{
   *w = block_width;
   *h = block_height;
}

#define ACROSS 128u
#define DOWN 128u
#define CHECK(call) do { VkResult r_ = (call); if (r_ != VK_SUCCESS) { \
   fprintf(stderr, "%s: %d\n", #call, r_); exit(2); } } while (0)

/* struct vn_unpack_params */
struct params {
   VkDeviceAddress src, dst, luts;
   uint32_t blocks[2], src_row, src_slice, dst_row, dst_slice, kind, table;
};

struct buffer {
   VkBuffer buffer;
   VkDeviceMemory memory;
   VkDeviceAddress address;
   void *map;
};

static VkPhysicalDevice physical;
static VkDevice device;
static VkQueue queue;
static VkCommandPool pool;
static VkPipelineLayout layout;

static struct buffer make_buffer(VkDeviceSize size)
{
   struct buffer b;
   CHECK(vkCreateBuffer(device, &(VkBufferCreateInfo){
      .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = size,
      .usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT }, NULL, &b.buffer));
   VkMemoryRequirements req;
   vkGetBufferMemoryRequirements(device, b.buffer, &req);
   VkPhysicalDeviceMemoryProperties props;
   vkGetPhysicalDeviceMemoryProperties(physical, &props);
   const VkMemoryPropertyFlags wanted = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
   uint32_t type = 0;
   while (type < props.memoryTypeCount && (!(req.memoryTypeBits & (1u << type)) ||
          (props.memoryTypes[type].propertyFlags & wanted) != wanted))
      type++;
   const VkMemoryAllocateFlagsInfo flags = {
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO, .flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT };
   CHECK(vkAllocateMemory(device, &(VkMemoryAllocateInfo){
      .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, .pNext = &flags,
      .allocationSize = req.size, .memoryTypeIndex = type }, NULL, &b.memory));
   CHECK(vkBindBufferMemory(device, b.buffer, b.memory, 0));
   CHECK(vkMapMemory(device, b.memory, 0, VK_WHOLE_SIZE, 0, &b.map));
   b.address = vkGetBufferDeviceAddress(device, &(VkBufferDeviceAddressInfo){
      .sType = VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO, .buffer = b.buffer });
   return b;
}

static void open_device(void)
{
   VkInstance instance;
   CHECK(vkCreateInstance(&(VkInstanceCreateInfo){
      .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
      .pApplicationInfo = &(VkApplicationInfo){ .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
                                                .apiVersion = VK_API_VERSION_1_2 } }, NULL, &instance));
   uint32_t one = 1;
   vkEnumeratePhysicalDevices(instance, &one, &physical);
   VkPhysicalDeviceProperties props;
   vkGetPhysicalDeviceProperties(physical, &props);
   printf("device: %s\n", props.deviceName);

   const VkPhysicalDeviceVulkan12Features feats = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES, .bufferDeviceAddress = true };
   CHECK(vkCreateDevice(physical, &(VkDeviceCreateInfo){
      .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .pNext = &feats, .queueCreateInfoCount = 1,
      .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){ .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
         .queueCount = 1, .pQueuePriorities = &(float){ 1 } } }, NULL, &device));
   vkGetDeviceQueue(device, 0, 0, &queue);
   CHECK(vkCreateCommandPool(device, &(VkCommandPoolCreateInfo){
      .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO }, NULL, &pool));
   CHECK(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){
      .sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .pushConstantRangeCount = 1,
      .pPushConstantRanges = &(VkPushConstantRange){ VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(struct params) } },
      NULL, &layout));
}

static VkPipeline make_pipeline(const char *path, uint32_t w, uint32_t h)
{
   static uint32_t code[1 << 18];
   FILE *f = fopen(path, "rb");
   const size_t size = f ? fread(code, 1, sizeof(code), f) : 0;
   if (!size) { perror(path); exit(2); }
   fclose(f);
   VkShaderModule module;
   CHECK(vkCreateShaderModule(device, &(VkShaderModuleCreateInfo){
      .sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = size, .pCode = code }, NULL, &module));
   const uint32_t values[2] = { w, h };
   const VkSpecializationMapEntry entries[2] = { { 0, 0, 4 }, { 1, 4, 4 } };
   const VkSpecializationInfo spec = { 2, entries, sizeof(values), values };
   VkPipeline pipeline;
   CHECK(vkCreateComputePipelines(device, VK_NULL_HANDLE, 1, &(VkComputePipelineCreateInfo){
      .sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
      .stage = { .sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_COMPUTE_BIT,
                 .module = module, .pName = "main", .pSpecializationInfo = w ? &spec : NULL },
      .layout = layout }, NULL, &pipeline));
   vkDestroyShaderModule(device, module, NULL);
   return pipeline;
}

static void run(VkPipeline pipeline, const struct params *p, uint32_t group)
{
   VkCommandBuffer cmd;
   CHECK(vkAllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){
      .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = pool, .commandBufferCount = 1 }, &cmd));
   CHECK(vkBeginCommandBuffer(cmd, &(VkCommandBufferBeginInfo){ .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO }));
   vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
   vkCmdPushConstants(cmd, layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(*p), p);
   vkCmdDispatch(cmd, (p->blocks[0] + group - 1) / group, (p->blocks[1] + group - 1) / group, 1);
   CHECK(vkEndCommandBuffer(cmd));
   CHECK(vkQueueSubmit(queue, 1, &(VkSubmitInfo){
      .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &cmd }, VK_NULL_HANDLE));
   CHECK(vkQueueWaitIdle(queue));
   vkFreeCommandBuffers(device, pool, 1, &cmd);
}

/* As vn_unpack_create_luts() lays them out, with one partition table. */
static uint32_t fill_luts(uint32_t *map, uint32_t w, uint32_t h)
{
   astc_decoder_lut_holder l;
   _mesa_init_astc_decoder_luts(&l);
   const astc_decoder_lut *luts[] = { &l.color_endpoint, &l.color_endpoint_unquant, &l.weights,
                                      &l.weights_unquant, &l.trits_quints };
   const uint32_t bytes[] = { 4, 1, 4, 1, 2 };
   uint32_t at = 5;
   for (int i = 0; i < 5; i++) {
      map[i] = at;
      for (size_t j = 0; j < luts[i]->size_B / bytes[i]; j++) {
         uint32_t word = 0;
         memcpy(&word, (const uint8_t *)luts[i]->data + j * bytes[i], bytes[i]);
         map[at++] = word;
      }
   }
   unsigned width, height;
   const void *partitions = _mesa_get_astc_decoder_partition_table(w, h, &width, &height);
   memcpy(map + at, partitions, width * height);
   return at;
}

int main(int argc, char **argv)
{
   static const struct { const char *name; mesa_format format; uint32_t kind, w, h, block, texel; } cases[] = {
      { "ETC2 RGB", MESA_FORMAT_ETC2_RGB8, 0, 4, 4, 8, 4 },
      { "ETC2 RGB A1", MESA_FORMAT_ETC2_RGB8_PUNCHTHROUGH_ALPHA1, 1, 4, 4, 8, 4 },
      { "ETC2 RGBA", MESA_FORMAT_ETC2_RGBA8_EAC, 2, 4, 4, 16, 4 },
      { "EAC R", MESA_FORMAT_ETC2_R11_EAC, 3, 4, 4, 8, 2 },
      { "EAC R signed", MESA_FORMAT_ETC2_SIGNED_R11_EAC, 4, 4, 4, 8, 2 },
      { "EAC RG", MESA_FORMAT_ETC2_RG11_EAC, 5, 4, 4, 16, 4 },
      { "EAC RG signed", MESA_FORMAT_ETC2_SIGNED_RG11_EAC, 6, 4, 4, 16, 4 },
#define ASTC(w, h) { "ASTC " #w "x" #h, MESA_FORMAT_RGBA_ASTC_##w##x##h, 7, w, h, 16, 4 }
      ASTC(4, 4), ASTC(5, 4), ASTC(5, 5), ASTC(6, 5), ASTC(6, 6), ASTC(8, 5), ASTC(8, 6),
      ASTC(8, 8), ASTC(10, 5), ASTC(10, 6), ASTC(10, 8), ASTC(10, 10), ASTC(12, 10), ASTC(12, 12),
   };
   if (argc != 3) { fprintf(stderr, "usage: unpack_textures ETC2.spv ASTC.spv\n"); return 2; }
   open_device();
   struct buffer src = make_buffer(ACROSS * DOWN * 16), dst = make_buffer(ACROSS * DOWN * 144 * 4);
   struct buffer luts = make_buffer(1 << 20);
   uint8_t *expected = malloc(ACROSS * DOWN * 144 * 4);
   const VkPipeline etc2 = make_pipeline(argv[1], 0, 0);
   uint64_t seed = 0x9e3779b97f4a7c15ull;
   int failed = 0;

   for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); i++) {
      const uint32_t w = cases[i].w, h = cases[i].h, texel = cases[i].texel, block = cases[i].block;
      const bool astc = cases[i].kind == 7;
      uint8_t *bits = src.map;
      for (uint32_t j = 0; j < ACROSS * DOWN * block; j++) {
         seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
         bits[j] = seed >> 32;
      }
      /* Blocks of one color as encoders write them, for every whole region.
       * Random ones name impossible regions, there the decoders may differ. */
      for (uint32_t b = 0; astc && b < ACROSS * DOWN; b++) {
         uint8_t *one = bits + b * block;
         if (b % 32 == 0 || (one[0] == 0xfc && (one[1] & 1)))
            memcpy(one, "\xfc\xfd\xff\xff\xff\xff\xff\xff", 8);
      }
      const uint32_t stride = ACROSS * w * texel;
      struct params p = {
         .src = src.address, .dst = dst.address, .luts = luts.address, .blocks = { ACROSS, DOWN },
         .src_row = ACROSS * block / 4, .src_slice = ACROSS * DOWN * block / 4,
         .dst_row = stride / 4, .dst_slice = stride / 4 * DOWN * h, .kind = cases[i].kind };
      if (astc)
         p.table = fill_luts(luts.map, w, h);
      memset(dst.map, 0xa5, ACROSS * DOWN * 144 * 4);
      const VkPipeline pipeline = astc ? make_pipeline(argv[2], w, h) : etc2;
      run(pipeline, &p, astc ? 1 : 8);

      block_width = w;
      block_height = h;
      if (astc)
         _mesa_unpack_astc_2d_ldr(expected, stride, src.map, ACROSS * block, ACROSS * w, DOWN * h, cases[i].format);
      else
         _mesa_unpack_etc2_format(expected, stride, src.map, ACROSS * block, ACROSS * w, DOWN * h, cases[i].format, false);

      uint32_t wrong = 0, refused = 0, most = 0;
      int first = -1;
      for (uint32_t b = 0; b < ACROSS * DOWN; b++) {
         bool same = true, magenta = astc;
         for (uint32_t y = 0; y < h; y++) {
            const size_t at = (size_t)(b / ACROSS * h + y) * stride + b % ACROSS * w * texel;
            same &= !memcmp(expected + at, (uint8_t *)dst.map + at, w * texel);
            for (uint32_t x = 0; x < w * texel; x++)
               most = MAX2(most, abs(expected[at + x] - ((uint8_t *)dst.map)[at + x]));
            for (uint32_t x = 0; x < w && magenta; x++)
               magenta = !memcmp(expected + at + x * texel, "\xff\x00\xff\xff", 4);
         }
         refused += magenta;
         if (!same && !wrong++)
            first = b;
      }
      printf("%-14s %u blocks, %u invalid, %u differ", cases[i].name, ACROSS * DOWN, refused, wrong);
      if (first >= 0) {
         printf(" by up to %u, first %d:", most, first);
         for (uint32_t j = 0; j < block; j++)
            printf("%02x", bits[first * block + j]);
         failed++;
      }
      printf("\n");
   }
   printf("%s\n", failed ? "FAIL" : "PASS");
   return failed != 0;
}
