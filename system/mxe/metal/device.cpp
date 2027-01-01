#include "kept.h"
#include "shared.h"
#include <algorithm>
#include <memory>
#include <new>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <vector>

namespace metal {
// Each candidate gets fresh state, but all share one Vulkan instance.
static Device *openDevice(decltype(Device::driver) driver, VkInstance instance,
                          VkPhysicalDevice physical, PFN_vkDestroyDevice destroyDevice) {
  auto discard = [&](Device *d) {
    if (d->device) destroyDevice(d->device, nullptr);
    delete d;
  };
  std::unique_ptr<Device, decltype(discard)> d(new (std::nothrow) Device{}, discard);
  if (!d) return nullptr;
  d->driver = driver;
  d->instance = instance;
  d->physical = physical;
  auto get = [&](const char *n) { return driver(instance, n); };
#define I(n) auto n = reinterpret_cast<PFN_vk##n>(get("vk" #n)); if (!n) return nullptr;
  I(GetPhysicalDeviceFeatures2) I(GetPhysicalDeviceProperties) I(GetPhysicalDeviceMemoryProperties) I(GetPhysicalDeviceQueueFamilyProperties) I(CreateDevice) I(GetDeviceQueue) I(EnumerateDeviceExtensionProperties)
  VkPhysicalDeviceProperties p; GetPhysicalDeviceProperties(d->physical, &p);
  // A working Windows Vulkan driver can itself expose a CPU renderer.
  // Keep CPU work local instead of going through the service for it.
  if (driver == mxe_venus_proc && p.deviceType == VK_PHYSICAL_DEVICE_TYPE_CPU) return nullptr;
  strncpy(d->name, p.deviceName, sizeof d->name - 1); d->vendor = p.vendorID; d->model = p.deviceID; d->apart = p.deviceType == VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU; GetPhysicalDeviceMemoryProperties(d->physical, &d->memory);
  VkQueueFamilyProperties families[16]; uint32_t n = 16; GetPhysicalDeviceQueueFamilyProperties(d->physical, &n, families); uint32_t f = 0; while (f < n && (families[f].queueFlags & 3) != 3) f++; if (p.apiVersion < VK_API_VERSION_1_3 || f == n) return nullptr; d->family = f;
  // Shaders of Metal follow addresses, so a device without them is of no use.
  VkPhysicalDeviceVulkan13Features v13{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES}; VkPhysicalDeviceVulkan12Features v12{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES, &v13}; VkPhysicalDeviceVulkan11Features v11{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES, &v12}; VkPhysicalDeviceFeatures2 all{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2, &v11};
  VkPhysicalDeviceDynamicRenderingLocalReadFeaturesKHR read{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_LOCAL_READ_FEATURES_KHR}; VkPhysicalDeviceRasterizationOrderAttachmentAccessFeaturesEXT order{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT};
  uint32_t have = 0;
  if (EnumerateDeviceExtensionProperties(d->physical, nullptr, &have, nullptr) != VK_SUCCESS) return nullptr;
  std::vector<VkExtensionProperties> list(have);
  if (have && EnumerateDeviceExtensionProperties(d->physical, nullptr, &have, list.data()) != VK_SUCCESS) return nullptr;
  list.resize(have);
  const char *reading = VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXTENSION_NAME, *ordering = VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXTENSION_NAME; auto has = [&](const char *n) { for (const VkExtensionProperties &x : list) if (!strcmp(x.extensionName, n)) return true; return false; };
  if (has(reading)) { read.pNext = v13.pNext; v13.pNext = &read; } if (has(ordering)) { order.pNext = v13.pNext; v13.pNext = &order; }
  GetPhysicalDeviceFeatures2(d->physical, &all); if (!v12.bufferDeviceAddress || !v13.dynamicRendering || !v12.shaderFloat16 || !v12.shaderInt8 || !v12.descriptorBindingPartiallyBound || !v11.shaderDrawParameters || !all.features.shaderInt64) return nullptr;
  float first = 1; VkDeviceQueueCreateInfo q{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO}; q.queueFamilyIndex = f; q.queueCount = 1; q.pQueuePriorities = &first; VkDeviceCreateInfo c{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, &all}; c.queueCreateInfoCount = 1; c.pQueueCreateInfos = &q;
  const char *shared = VK_EXT_EXTERNAL_MEMORY_HOST_EXTENSION_NAME, *rows = VK_EXT_IMAGE_DRM_FORMAT_MODIFIER_EXTENSION_NAME, *used[4]; bool sharing = false; c.ppEnabledExtensionNames = used; 
  for (const VkExtensionProperties &x : list) { if (!strcmp(x.extensionName, shared)) { sharing = true; used[c.enabledExtensionCount++] = shared; } if (!strcmp(x.extensionName, rows)) { d->explicit_rows = true; used[c.enabledExtensionCount++] = rows; } }
  if (has(reading)) used[c.enabledExtensionCount++] = reading; if (has(ordering)) used[c.enabledExtensionCount++] = ordering; d->fetch = read.dynamicRenderingLocalRead; d->each_sample = all.features.sampleRateShading; d->ordered = d->fetch && order.rasterizationOrderColorAttachmentAccess;
  // Without a graphics card, threads of the driver do the work. They get what
  // the program leaves, or its sound has gaps. They take over the priority of
  // this thread, which is lowered only if it may go up again.
  bool behind = !setpriority(PRIO_PROCESS, 0, -1) && !setpriority(PRIO_PROCESS, 0, 1);
  VkDevice created;
  VkResult made = CreateDevice(d->physical, &c, nullptr, &created); if (behind) setpriority(PRIO_PROCESS, 0, 0);
  if (made != VK_SUCCESS) return nullptr;
  d->device = created;
  GetDeviceQueue(d->device, f, 0, &d->queue);
#define F(n) if (!(d->n = reinterpret_cast<PFN_vk##n>(get("vk" #n)))) return nullptr;
  MXE_VULKAN(F)
#undef F
#undef I
  if (sharing) d->GetMemoryHostPointerPropertiesEXT = reinterpret_cast<PFN_vkGetMemoryHostPointerPropertiesEXT>(get("vkGetMemoryHostPointerPropertiesEXT"));
  return d.release();
}

static Device *start(decltype(Device::driver) driver) {
  auto create = reinterpret_cast<PFN_vkCreateInstance>(driver(nullptr, "vkCreateInstance"));
  if (!create) return nullptr;
  VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO};
  app.pApplicationName = "MXE";
  app.apiVersion = VK_API_VERSION_1_3;
  VkInstanceCreateInfo in{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
  in.pApplicationInfo = &app;
  VkInstance instance;
  if (create(&in, nullptr, &instance) != VK_SUCCESS) return nullptr;
  auto destroy = reinterpret_cast<PFN_vkDestroyInstance>(driver(instance, "vkDestroyInstance"));
  if (!destroy) return nullptr;
  auto discard = [destroy](VkInstance i) { destroy(i, nullptr); };
  std::unique_ptr<VkInstance_T, decltype(discard)> owner(instance, discard);
  auto destroyDevice = reinterpret_cast<PFN_vkDestroyDevice>(driver(instance, "vkDestroyDevice"));
  auto enumerate = reinterpret_cast<PFN_vkEnumeratePhysicalDevices>(driver(instance, "vkEnumeratePhysicalDevices"));
  if (!destroyDevice || !enumerate) return nullptr;

  // A CPU can precede a usable GPU. Refresh a growing list, but never
  // let hotplug keep a program from reaching its local fallback.
  std::vector<VkPhysicalDevice> devices;
  for (int attempt = 0; attempt < 3; ++attempt) {
    uint32_t count = 0;
    if (enumerate(instance, &count, nullptr) != VK_SUCCESS || !count) return nullptr;
    devices.resize(count);
    VkResult result = enumerate(instance, &count, devices.data());
    if (result != VK_SUCCESS && result != VK_INCOMPLETE) return nullptr;
    devices.resize(count);
    if (result == VK_SUCCESS) break;
  }
  for (auto physical : devices) {
    if (Device *d = openDevice(driver, instance, physical, destroyDevice)) {
      owner.release();
      return d;
    }
  }
  return nullptr;
}

// Venus reaches the graphics card through the kernel of anyOS. Without one, the processor draws.
Device *device() {
  static Device *d = [] {
    Device *chosen = start(mxe_venus_proc);
    if (!chosen) chosen = start(vk_icdGetInstanceProcAddr);
    if (chosen) {
      const bool venus = chosen->driver == mxe_venus_proc;
      // The test switch changes memory handling, never the selected driver.
      chosen->card = venus || getenv("MXE_METAL_CARD") != nullptr;
      const char *mode = getenv("MXE_METAL");
      if (mode && !strcmp(mode, "trace"))
        fprintf(stderr, "MXE Metal: %s device \"%s\"\n", venus ? "Venus" : "local", chosen->name);
    }
    return chosen;
  }();
  return d;
}

int Device::kind(uint32_t allowed, VkMemoryPropertyFlags wanted) const { for (uint32_t i = 0; i < memory.memoryTypeCount; i++) if (allowed >> i & 1 && (memory.memoryTypes[i].propertyFlags & wanted) == wanted) return int(i); return -1; }

VkBufferCreateInfo buffer_info(uint64_t bytes) {
  VkBufferCreateInfo i{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO}; i.size = bytes; i.usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT; return i;
}
Buffer *buffer(uint64_t bytes, void *theirs, bool raw, bool own) {
  Device *d = device(); if (d && !d->lost && theirs && !d->GetMemoryHostPointerPropertiesEXT) return share(bytes, theirs); if (!d || d->lost || !bytes || (theirs && (!d->GetMemoryHostPointerPropertiesEXT || (uintptr_t(theirs) | bytes) & 4095))) return nullptr;
  own = own && !theirs && !raw && d->card;
  if (Buffer *b = theirs ? nullptr : kept_buffer(bytes, own)) { b->uses = 1; if (own) b->fresh = true; else if (!raw) memset(b->contents, 0, bytes); return b; }
  auto *b = new (std::nothrow) Buffer; if (!b) return nullptr; b->bytes = bytes; b->own = own;
  VkBufferCreateInfo i = buffer_info(own ? (bytes + 3) & ~3ull : bytes);  // the card clears whole words
  const VkExternalMemoryHandleTypeFlagBits from = VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT; VkExternalMemoryBufferCreateInfo outside{VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_BUFFER_CREATE_INFO, nullptr, from}; if (theirs) i.pNext = &outside;
  if (!d->good(d->CreateBuffer(d->device, &i, nullptr, &b->buffer))) { release(b); return nullptr; } VkMemoryRequirements r; d->GetBufferMemoryRequirements(d->device, b->buffer, &r);
  // Programs read results through the same pointer, which is slow without a cache.
  const VkMemoryPropertyFlags seen = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT; if (theirs) { VkMemoryHostPointerPropertiesEXT p{VK_STRUCTURE_TYPE_MEMORY_HOST_POINTER_PROPERTIES_EXT}; if (!d->good(d->GetMemoryHostPointerPropertiesEXT(d->device, from, theirs, &p)) || r.size > bytes) { release(b); return nullptr; } r.memoryTypeBits &= p.memoryTypeBits; }
  // What only the card uses stays off the bus: a kernel that writes many small values apart from each other takes a hundred times as long there.
  int k = d->kind(r.memoryTypeBits, own ? VkMemoryPropertyFlags(VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) : seen | VK_MEMORY_PROPERTY_HOST_CACHED_BIT); if (k < 0) k = d->kind(r.memoryTypeBits, seen); if (k < 0) { release(b); return nullptr; } b->kind = uint32_t(k);
  VkMemoryAllocateFlagsInfo f{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO}; f.flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT; // A device may draw blocks of pixels past the last row of a texture in the buffer.
  b->room = theirs ? r.size : r.size + (bytes >> 16 ? 262144 : 4096); VkMemoryAllocateInfo a{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &f, b->room, uint32_t(k)}; VkImportMemoryHostPointerInfoEXT in{VK_STRUCTURE_TYPE_IMPORT_MEMORY_HOST_POINTER_INFO_EXT, nullptr, from, theirs}; if (theirs) f.pNext = &in;
  if (!theirs) { uint64_t step = raw || bytes >= 4096 ? std::max<uint64_t>(r.alignment, 4096) : r.alignment; if (!take(b->kind, b->room, step, true, b->piece) && !(drop_kept() && take(b->kind, b->room, step, true, b->piece))) { release(b); return own ? buffer(bytes, nullptr, raw) : nullptr; } b->memory = b->piece.memory; b->start = b->piece.offset; b->contents = b->piece.contents; }
  else if (!d->good(d->AllocateMemory(d->device, &a, nullptr, &b->memory)) || !d->good(d->MapMemory(d->device, b->memory, 0, VK_WHOLE_SIZE, 0, &b->contents))) { release(b); return nullptr; }
  if (!d->good(d->BindBufferMemory(d->device, b->buffer, b->memory, b->start))) { release(b); return nullptr; }
  VkBufferDeviceAddressInfo at{VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO, nullptr, b->buffer}; b->address = d->GetBufferDeviceAddress(d->device, &at); if (own) b->fresh = true; else if (!theirs && !raw) memset(b->contents, 0, bytes); return b;
}
void clear(VkCommandBuffer c, Buffer *b) { device()->CmdFillBuffer(c, b->buffer, 0, VK_WHOLE_SIZE, 0); }
bool clear_now(Buffer *b) { return !b->fresh.exchange(false) || now([](VkCommandBuffer c, void *x) { clear(c, static_cast<Buffer *>(x)); }, b); }
void release(Buffer *b) { if (b->place || b->whole) give_back(b); else if (!b->address || !keep(b)) destroy(b); }
void destroy(Buffer *b) { Device *d = device(); if (b->buffer) d->DestroyBuffer(d->device, b->buffer, nullptr); if (b->piece.block) give(b->piece); else if (b->memory) d->FreeMemory(d->device, b->memory, nullptr); delete b; }

void barrier(VkCommandBuffer c) { VkMemoryBarrier m{VK_STRUCTURE_TYPE_MEMORY_BARRIER, nullptr, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT}; device()->CmdPipelineBarrier(c, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT | VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &m, 0, nullptr, 0, nullptr); }

bool now(void (*record)(VkCommandBuffer, void *), void *with) {
  Device *d = device(); if (!d || d->lost) return false; VkCommandPoolCreateInfo p{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO}; p.queueFamilyIndex = d->family; VkCommandPool pool; if (!d->good(d->CreateCommandPool(d->device, &p, nullptr, &pool))) return false;
  VkCommandBufferAllocateInfo a{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, nullptr, pool, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}; VkCommandBuffer c; VkCommandBufferBeginInfo b{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}; VkFenceCreateInfo f{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}; VkFence fence = 0;
  bool ok = d->good(d->AllocateCommandBuffers(d->device, &a, &c)) && d->good(d->BeginCommandBuffer(c, &b)) && d->good(d->CreateFence(d->device, &f, nullptr, &fence));
  if (ok) { barrier(c); record(c, with); barrier(c); VkSubmitInfo s{VK_STRUCTURE_TYPE_SUBMIT_INFO}; s.commandBufferCount = 1; s.pCommandBuffers = &c; ok = d->good(d->EndCommandBuffer(c)); if (ok) { std::lock_guard<std::mutex> one(d->submitting); ok = d->good(d->QueueSubmit(d->queue, 1, &s, fence)); } ok = ok && d->good(d->WaitForFences(d->device, 1, &fence, VK_TRUE, UINT64_MAX)); }
  if (fence) d->DestroyFence(d->device, fence, nullptr); d->DestroyCommandPool(d->device, pool, nullptr); return ok;
}
}  // namespace metal
