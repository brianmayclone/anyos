/* Record one command buffer with far more than 8 MiB of commands, run it and
 * check every word that it wrote. Then reset it and record other data.
 *
 * Usage: long_commands [MiB]. "LONG COMMANDS PASS" is the last line of a good run.
 * vulkan_probe/build.sh links it with the driver of anyOS. For the installed
 * loader: cc -O2 -DLOADER tests/graphics/long_commands.c -o long_commands -ldl */
#define VK_NO_PROTOTYPES
#ifdef LOADER
#include <dlfcn.h>
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan_core.h>

/* The most that one command may carry. Different lengths move the borders. */
enum { WORDS = 16384, PARTS = 64 };

#define FUNCTIONS(F) \
  F(EnumeratePhysicalDevices) F(GetPhysicalDeviceProperties) F(GetPhysicalDeviceMemoryProperties) \
  F(GetPhysicalDeviceQueueFamilyProperties) F(CreateDevice) F(GetDeviceQueue) F(CreateBuffer) \
  F(GetBufferMemoryRequirements) F(AllocateMemory) F(BindBufferMemory) F(MapMemory) F(CreateCommandPool) \
  F(AllocateCommandBuffers) F(ResetCommandBuffer) F(BeginCommandBuffer) F(EndCommandBuffer) \
  F(CmdUpdateBuffer) F(CmdPipelineBarrier) F(QueueSubmit) F(CreateFence) F(WaitForFences) F(ResetFences) \
  F(DeviceWaitIdle) F(DestroyDevice) F(DestroyInstance)
#define DECLARE(name) static PFN_vk##name vk##name;
FUNCTIONS(DECLARE)

static void fail(const char *what, int code) {
  printf("LONG COMMANDS FAIL %s (%d)\n", what, code);
  exit(1);
}
#define DO(call) do { VkResult r_ = (call); if (r_ != VK_SUCCESS) fail(#call, r_); } while (0)

static uint32_t value(uint32_t round, uint32_t command, uint32_t word) {
  return (round * 0x9e3779b9u) ^ (command * 0x01000193u) ^ (word * 0x85ebca6bu);
}

static uint32_t length(uint32_t command) { return WORDS - command * 37 % 1000; }

int main(int argc, char **argv) {
  setvbuf(stdout, NULL, _IONBF, 0);
#ifdef LOADER
  void *loader = dlopen("libvulkan.so.1", RTLD_NOW);
  if (!loader) fail(dlerror(), 0);
  PFN_vkGetInstanceProcAddr get = (PFN_vkGetInstanceProcAddr)dlsym(loader, "vkGetInstanceProcAddr");
#else
  PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance, const char *);
  PFN_vkGetInstanceProcAddr get = vk_icdGetInstanceProcAddr;
#endif
  const uint32_t mib = argc > 1 ? atoi(argv[1]) : 24, commands = mib * 16;

  PFN_vkCreateInstance vkCreateInstance = (PFN_vkCreateInstance)get(NULL, "vkCreateInstance");
  VkInstance instance;
  DO(vkCreateInstance(&(VkInstanceCreateInfo){VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo =
      &(VkApplicationInfo){VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1}}, NULL, &instance));
#define LOAD(name) if (!(vk##name = (PFN_vk##name)get(instance, "vk" #name))) fail("no vk" #name, 0);
  FUNCTIONS(LOAD)

  uint32_t n = 1, family = 0;
  VkPhysicalDevice card;
  VkResult found = vkEnumeratePhysicalDevices(instance, &n, &card);
  if (found < 0 || !n) fail("no device", found);
  VkPhysicalDeviceProperties about;
  vkGetPhysicalDeviceProperties(card, &about);
  printf("LONG COMMANDS device \"%s\", %u commands with up to %u MiB\n", about.deviceName, commands, mib);
  VkQueueFamilyProperties families[16];
  n = 16;
  vkGetPhysicalDeviceQueueFamilyProperties(card, &n, families);
  while (family < n && !(families[family].queueFlags & (VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT))) family++;
  if (family == n) fail("no queue", 0);

  VkDevice device;
  VkQueue queue;
  DO(vkCreateDevice(card, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
      .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
          .queueFamilyIndex = family, .queueCount = 1, .pQueuePriorities = &(float){1}}}, NULL, &device));
  vkGetDeviceQueue(device, family, 0, &queue);

  const VkDeviceSize part = WORDS * 4, size = part * PARTS;
  VkBuffer buffer;
  VkMemoryRequirements need;
  VkPhysicalDeviceMemoryProperties kinds;
  VkDeviceMemory memory;
  uint32_t *result, kind = 0;
  DO(vkCreateBuffer(device, &(VkBufferCreateInfo){VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = size,
      .usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT}, NULL, &buffer));
  vkGetBufferMemoryRequirements(device, buffer, &need);
  vkGetPhysicalDeviceMemoryProperties(card, &kinds);
  const VkMemoryPropertyFlags wanted = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
  while (kind < kinds.memoryTypeCount && (!(need.memoryTypeBits >> kind & 1) ||
      (kinds.memoryTypes[kind].propertyFlags & wanted) != wanted)) kind++;
  if (kind == kinds.memoryTypeCount) fail("no memory", 0);
  DO(vkAllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
      .allocationSize = need.size, .memoryTypeIndex = kind}, NULL, &memory));
  DO(vkBindBufferMemory(device, buffer, memory, 0));
  DO(vkMapMemory(device, memory, 0, VK_WHOLE_SIZE, 0, (void **)&result));

  VkCommandPool pool;
  VkCommandBuffer list;
  VkFence fence;
  DO(vkCreateCommandPool(device, &(VkCommandPoolCreateInfo){VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
      .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT, .queueFamilyIndex = family}, NULL, &pool));
  DO(vkAllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
      .commandPool = pool, .commandBufferCount = 1}, &list));
  DO(vkCreateFence(device, &(VkFenceCreateInfo){VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}, NULL, &fence));

  uint32_t *data = malloc(part), *expected = malloc(size);
  if (!data || !expected) fail("no memory in the program", 0);
  memset(expected, 0, size);
  memset(result, 0, size);
  for (uint32_t round = 1; round <= 3; round++) {
    if (round > 1) DO(vkResetCommandBuffer(list, 0));
    DO(vkBeginCommandBuffer(list, &(VkCommandBufferBeginInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}));
    for (uint32_t c = 0; c < commands; c++) {
      const uint32_t words = length(c + round);
      for (uint32_t w = 0; w < words; w++) data[w] = value(round, c, w);
      memcpy(expected + c % PARTS * WORDS, data, words * 4);
      /* Later commands write over earlier ones, so their order counts too. */
      if (c && c % PARTS == 0)
        vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1,
            &(VkMemoryBarrier){VK_STRUCTURE_TYPE_MEMORY_BARRIER, .srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
            .dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT}, 0, NULL, 0, NULL);
      vkCmdUpdateBuffer(list, buffer, c % PARTS * part, words * 4, data);
    }
    vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 1,
        &(VkMemoryBarrier){VK_STRUCTURE_TYPE_MEMORY_BARRIER, .srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
        .dstAccessMask = VK_ACCESS_HOST_READ_BIT}, 0, NULL, 0, NULL);
    DO(vkEndCommandBuffer(list));
    DO(vkQueueSubmit(queue, 1, &(VkSubmitInfo){VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1,
        .pCommandBuffers = &list}, fence));
    DO(vkWaitForFences(device, 1, &fence, VK_TRUE, UINT64_MAX));
    DO(vkResetFences(device, 1, &fence));
    for (uint32_t w = 0; w < size / 4; w++)
      if (result[w] != expected[w]) {
        printf("round %u word %u: %08x instead of %08x\n", round, w, result[w], expected[w]);
        fail("wrong data", 0);
      }
    printf("LONG COMMANDS round %u good\n", round);
  }
  DO(vkDeviceWaitIdle(device));
  vkDestroyDevice(device, NULL);
  vkDestroyInstance(instance, NULL);
  puts("LONG COMMANDS PASS");
}
