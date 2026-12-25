#include "device.h"
#include <new>
#include <string.h>

namespace metal {
static Device *start() {
  auto *d = new (std::nothrow) Device{}; if (!d) return nullptr; auto get = [&](const char *n) { return vk_icdGetInstanceProcAddr(d->instance, n); };
#define I(n) auto n = reinterpret_cast<PFN_vk##n>(get("vk" #n)); if (!n) { delete d; return nullptr; }
  I(CreateInstance) VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO}; app.pApplicationName = "MXE"; app.apiVersion = VK_API_VERSION_1_3; VkInstanceCreateInfo in{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO}; in.pApplicationInfo = &app;
  if (CreateInstance(&in, nullptr, &d->instance)) { delete d; return nullptr; }
  I(EnumeratePhysicalDevices) I(GetPhysicalDeviceFeatures2) I(GetPhysicalDeviceProperties) I(GetPhysicalDeviceMemoryProperties) I(GetPhysicalDeviceQueueFamilyProperties) I(CreateDevice) I(GetDeviceQueue)
  uint32_t n = 1; if (EnumeratePhysicalDevices(d->instance, &n, &d->physical) < 0 || !n) { delete d; return nullptr; }
  VkPhysicalDeviceProperties p; GetPhysicalDeviceProperties(d->physical, &p); strncpy(d->name, p.deviceName, sizeof d->name - 1); GetPhysicalDeviceMemoryProperties(d->physical, &d->memory);
  VkQueueFamilyProperties families[16]; n = 16; GetPhysicalDeviceQueueFamilyProperties(d->physical, &n, families); uint32_t f = 0; while (f < n && (families[f].queueFlags & 3) != 3) f++; if (p.apiVersion < VK_API_VERSION_1_3 || f == n) { delete d; return nullptr; } d->family = f;
  // Shaders of Metal follow addresses, so a device without them is of no use.
  VkPhysicalDeviceVulkan13Features v13{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES}; VkPhysicalDeviceVulkan12Features v12{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES, &v13}; VkPhysicalDeviceVulkan11Features v11{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES, &v12}; VkPhysicalDeviceFeatures2 all{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2, &v11};
  GetPhysicalDeviceFeatures2(d->physical, &all); if (!v12.bufferDeviceAddress || !v13.dynamicRendering || !v12.shaderFloat16 || !v12.shaderInt8 || !v12.descriptorBindingPartiallyBound || !v11.shaderDrawParameters || !all.features.shaderInt64) { delete d; return nullptr; }
  float first = 1; VkDeviceQueueCreateInfo q{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO}; q.queueFamilyIndex = f; q.queueCount = 1; q.pQueuePriorities = &first; VkDeviceCreateInfo c{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, &all}; c.queueCreateInfoCount = 1; c.pQueueCreateInfos = &q;
  if (CreateDevice(d->physical, &c, nullptr, &d->device)) { delete d; return nullptr; } GetDeviceQueue(d->device, f, 0, &d->queue);
#define F(n) if (!(d->n = reinterpret_cast<PFN_vk##n>(get("vk" #n)))) { delete d; return nullptr; }
  MXE_VULKAN(F)
#undef F
#undef I
  return d;
}
Device *device() { static Device *d = start(); return d; }

int Device::kind(uint32_t allowed, VkMemoryPropertyFlags wanted) const { for (uint32_t i = 0; i < memory.memoryTypeCount; i++) if (allowed >> i & 1 && (memory.memoryTypes[i].propertyFlags & wanted) == wanted) return int(i); return -1; }

Buffer *buffer(uint64_t bytes) {
  Device *d = device(); if (!d || d->lost || !bytes) return nullptr; auto *b = new (std::nothrow) Buffer; if (!b) return nullptr; b->bytes = bytes;
  VkBufferCreateInfo i{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO}; i.size = bytes; i.usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT;
  if (!d->good(d->CreateBuffer(d->device, &i, nullptr, &b->buffer))) { release(b); return nullptr; } VkMemoryRequirements r; d->GetBufferMemoryRequirements(d->device, b->buffer, &r);
  // Programs read results through the same pointer, which is slow without a cache.
  const VkMemoryPropertyFlags seen = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT; int k = d->kind(r.memoryTypeBits, seen | VK_MEMORY_PROPERTY_HOST_CACHED_BIT); if (k < 0) k = d->kind(r.memoryTypeBits, seen); if (k < 0) { release(b); return nullptr; }
  VkMemoryAllocateFlagsInfo f{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO}; f.flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT; VkMemoryAllocateInfo a{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &f, r.size, uint32_t(k)};
  if (!d->good(d->AllocateMemory(d->device, &a, nullptr, &b->memory)) || !d->good(d->BindBufferMemory(d->device, b->buffer, b->memory, 0)) || !d->good(d->MapMemory(d->device, b->memory, 0, VK_WHOLE_SIZE, 0, &b->contents))) { release(b); return nullptr; }
  VkBufferDeviceAddressInfo at{VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO, nullptr, b->buffer}; b->address = d->GetBufferDeviceAddress(d->device, &at); memset(b->contents, 0, bytes); return b;
}
void release(Buffer *b) { Device *d = device(); if (b->buffer) d->DestroyBuffer(d->device, b->buffer, nullptr); if (b->memory) d->FreeMemory(d->device, b->memory, nullptr); delete b; }

void barrier(VkCommandBuffer c) { VkMemoryBarrier m{VK_STRUCTURE_TYPE_MEMORY_BARRIER, nullptr, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT}; device()->CmdPipelineBarrier(c, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT | VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &m, 0, nullptr, 0, nullptr); }

bool now(void (*record)(VkCommandBuffer, void *), void *with) {
  Device *d = device(); if (!d || d->lost) return false; VkCommandPoolCreateInfo p{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO}; p.queueFamilyIndex = d->family; VkCommandPool pool; if (!d->good(d->CreateCommandPool(d->device, &p, nullptr, &pool))) return false;
  VkCommandBufferAllocateInfo a{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, nullptr, pool, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}; VkCommandBuffer c; VkCommandBufferBeginInfo b{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}; VkFenceCreateInfo f{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}; VkFence fence = 0;
  bool ok = d->good(d->AllocateCommandBuffers(d->device, &a, &c)) && d->good(d->BeginCommandBuffer(c, &b)) && d->good(d->CreateFence(d->device, &f, nullptr, &fence));
  if (ok) { barrier(c); record(c, with); barrier(c); VkSubmitInfo s{VK_STRUCTURE_TYPE_SUBMIT_INFO}; s.commandBufferCount = 1; s.pCommandBuffers = &c; ok = d->good(d->EndCommandBuffer(c)); if (ok) { std::lock_guard<std::mutex> one(d->submitting); ok = d->good(d->QueueSubmit(d->queue, 1, &s, fence)); } ok = ok && d->good(d->WaitForFences(d->device, 1, &fence, VK_TRUE, UINT64_MAX)); }
  if (fence) d->DestroyFence(d->device, fence, nullptr); d->DestroyCommandPool(d->device, pool, nullptr); return ok;
}
}  // namespace metal
