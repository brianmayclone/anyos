// The Vulkan device behind Metal and the memory on it.
#pragma once
#include "metal.h"
#include "pool.h"
#include <vulkan/vulkan.h>
#include <atomic>
#include <map>
#include <mutex>

// The entries of the two Vulkan libraries: Lavapipe for the processor, Venus for a graphics card.
extern "C" PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance, const char *), mxe_venus_proc(VkInstance, const char *);

namespace metal {
#define MXE_VULKAN(F) \
  F(CreateBuffer) F(DestroyBuffer) F(GetBufferMemoryRequirements) F(AllocateMemory) F(FreeMemory) F(BindBufferMemory) F(MapMemory) F(GetBufferDeviceAddress) \
  F(CreateImage) F(DestroyImage) F(GetImageMemoryRequirements) F(GetImageSubresourceLayout) F(BindImageMemory) F(CreateImageView) F(DestroyImageView) F(CreateSampler) F(DestroySampler) \
  F(CreateCommandPool) F(DestroyCommandPool) F(AllocateCommandBuffers) F(BeginCommandBuffer) F(EndCommandBuffer) F(QueueSubmit) F(QueueWaitIdle) F(CreateFence) F(DestroyFence) F(WaitForFences) \
  F(CreateEvent) F(DestroyEvent) F(CmdSetEvent) F(CmdWaitEvents) F(CmdPipelineBarrier) F(CmdCopyBufferToImage) F(CmdCopyImageToBuffer) F(CmdCopyBuffer) F(CmdCopyImage) F(CmdFillBuffer) F(CmdBlitImage) \
  F(CreateShaderModule) F(DestroyShaderModule) F(CreateDescriptorSetLayout) F(DestroyDescriptorSetLayout) F(CreatePipelineLayout) F(DestroyPipelineLayout) F(CreateComputePipelines) F(CreateGraphicsPipelines) F(DestroyPipeline) \
  F(CreateDescriptorPool) F(DestroyDescriptorPool) F(AllocateDescriptorSets) F(UpdateDescriptorSets) F(CmdBindDescriptorSets) F(CmdPushConstants) F(CmdBindPipeline) \
  F(CmdDispatch) F(CmdDispatchIndirect) F(CmdDraw) F(CmdDrawIndexed) F(CmdDrawIndirect) F(CmdDrawIndexedIndirect) F(CmdBindIndexBuffer) F(CmdBindVertexBuffers) F(CmdBeginRendering) F(CmdEndRendering) \
  F(CmdSetViewport) F(CmdSetScissor) F(CmdSetDepthBias) F(CmdSetBlendConstants) F(CmdSetStencilCompareMask) F(CmdSetStencilWriteMask) F(CmdSetStencilReference) \
  F(CmdSetCullMode) F(CmdSetFrontFace) F(CmdSetPrimitiveTopology) F(CmdSetPrimitiveRestartEnable) F(CmdSetDepthTestEnable) F(CmdSetDepthWriteEnable) F(CmdSetDepthCompareOp) F(CmdSetStencilTestEnable) F(CmdSetStencilOp) F(CmdSetDepthBiasEnable)

struct Device {
  PFN_vkVoidFunction (*driver)(VkInstance, const char *); VkInstance instance; VkPhysicalDevice physical; VkDevice device; VkQueue queue; uint32_t family; char name[256]; uint32_t vendor, model;
  VkPhysicalDeviceMemoryProperties memory;
  bool fetch, ordered;  // VK_KHR_dynamic_rendering_local_read: functions read the target they write to; VK_EXT_rasterization_order_attachment_access: one after the other without a barrier
  bool card;    // a graphics card with an arrangement of its own for pictures
  bool apart;   // it has memory of its own, and the way to that of the computer is long
  bool explicit_rows;  // VK_EXT_image_drm_format_modifier: pictures with any number of bytes per row
  /// Makes memory of the program usable for the device. NULL if the driver cannot do that.
  PFN_vkGetMemoryHostPointerPropertiesEXT GetMemoryHostPointerPropertiesEXT;
  std::mutex submitting;          // a queue takes one caller at a time
  std::atomic<bool> lost{false};  // after VK_ERROR_DEVICE_LOST nothing more is asked of it
#define F(n) PFN_vk##n n;
  MXE_VULKAN(F)
#undef F
  bool good(VkResult r) { if (r == VK_ERROR_DEVICE_LOST) lost = true; return r == VK_SUCCESS; }
  /// The number of a kind of memory with these properties, or -1.
  int kind(uint32_t allowed, VkMemoryPropertyFlags wanted) const;
};
/// The one device of the process. NULL if there is none.
Device *device();

enum class Kind : uint32_t { Buffer = 0x4d42, Texture, Sampler, Pipeline, Commands };
struct Object { Kind kind; explicit Object(Kind k) : kind(k) {} };
struct Buffer : Object { Buffer() : Object(Kind::Buffer) {} VkBuffer buffer = 0; Piece piece; VkDeviceMemory memory = 0; uint64_t start = 0; void *contents = nullptr; uint64_t address = 0, bytes = 0, room = 0; uint32_t kind = 0;  // It starts at `start` in `memory`. `room`: with the unused end
  void *place = nullptr; struct Copy *copy = nullptr; Buffer *whole = nullptr; uint32_t uses = 1; std::map<uint64_t, uint64_t> gone;
  bool own = false; std::atomic<bool> fresh{false}; };  // in the memory of the card, where the program cannot see it; `fresh`: it has yet to be cleared, before the first commands that use it  // see shared.cpp: where the driver had put the memory; see copied.cpp; the buffer that this one is a part of; what the program gave back, end by start
/// How the pixels of a format lie in memory: compressed ones come in blocks.
struct Format { VkFormat format; uint8_t block, side; VkImageAspectFlags aspect; bool alpha; };
Format format(uint32_t metal);
struct Texture : Object {
  Texture() : Object(Kind::Texture) {}
  VkImage image = 0; Piece piece; Texture *parent = nullptr; Format format{}; MXEMetalTexture made{};
  bool reverseStorage = false;  // BGR10A2 storage accessed through an RGB10A2 view
  VkImageView sampled = 0, stored = 0;  // stored only if the program writes to it
  std::map<uint64_t, VkImageView> targets; std::mutex lock; VkImageTiling tiling = VK_IMAGE_TILING_OPTIMAL;
  std::atomic<uint32_t> uses{1};
  Buffer *home = nullptr; uint64_t home_offset = 0, home_row = 0;  // see shared.h: the buffer that has the pixels for the program
  Texture *drawn = nullptr;  // drawing goes there, because the memory of the program ends before the last block of pixels
};
/// Whether kernels can write to images of this kind.
bool storable(const Format &f, VkImageTiling tiling);
struct Sampler : Object { Sampler() : Object(Kind::Sampler) {} VkSampler sampler = 0; };

/// `theirs` is NULL or memory of the program that the buffer shares, in whole pages. NULL if that does not work.
/// Its memory is empty, unless `raw`. It starts at a page, if it is `raw` or as long as one.
/// `own`: only the card uses it, so it lies in the memory of the card if there is some. Such a buffer has no contents
/// for the program, and it is cleared later, see `fresh`.
Buffer *buffer(uint64_t bytes, void *theirs = nullptr, bool raw = false, bool own = false);
/// Clears it at once if that is still to be done.
bool clear_now(Buffer *b);
/// As a part of commands that run before all others that use it.
void clear(VkCommandBuffer c, Buffer *b);
/// Without waiting for another use, see kept.h.
void destroy(Buffer *b);
VkBufferCreateInfo buffer_info(uint64_t bytes);
void release(Buffer *b);
void release(Texture *t);
void destroy(Texture *t);
void release(Sampler *s);
/// An object that a program handed in, or NULL if it is something else.
template <class T> T *of(uint64_t v, Kind k) { auto *o = reinterpret_cast<Object *>(v); return o && o->kind == k ? static_cast<T *>(o) : nullptr; }
/// One mipmap and layer of a texture to draw into. Lives as long as the texture.
VkImageView target(Texture *t, uint32_t mipmap, uint32_t layer, uint32_t layers);
/// 1 for formats of whole numbers, 2 if they have a sign, else 0.
int whole_numbers(VkFormat f);
/// A small empty texture for a place in a shader that the program left free. `shape` and `kind` as in the layout of MXEShader.
Texture *nothing(const char *shape, char kind);
Sampler *plain_sampler();
Sampler *fixed_sampler(uint64_t state);  // written in the code of a shader
/// Runs what `record` writes and waits for it.
bool now(void (*record)(VkCommandBuffer, void *), void *with);
template <class T> bool now(T record) { return now([](VkCommandBuffer c, void *p) { (*static_cast<T *>(p))(c); }, &record); }
/// Everything before is finished and visible to everything after.
void barrier(VkCommandBuffer c);
}  // namespace metal
