#include "shared.h"
#include "kept.h"
#include <map>
#include <new>
#include <string>
#include <string.h>

namespace metal {
enum Type { D1, D1Array, D2, D2Array, D2Samples, Cube, CubeArray, D3, D2SamplesArray };
enum Usage { Read = 1, Write = 2, Target = 4 };

Format format(uint32_t m) {
  const VkImageAspectFlags C = VK_IMAGE_ASPECT_COLOR_BIT, D = VK_IMAGE_ASPECT_DEPTH_BIT, S = VK_IMAGE_ASPECT_STENCIL_BIT;
#define P(n, v, b) case n: return {VK_FORMAT_##v, b, 1, C, false};
#define B(n, v, b) case n: return {VK_FORMAT_##v##_BLOCK, b, 4, C, false};
  switch (m) {
    case 1: return {VK_FORMAT_R8_UNORM, 1, 1, C, true};  // only alpha
    P(10, R8_UNORM, 1) P(11, R8_SRGB, 1) P(12, R8_SNORM, 1) P(13, R8_UINT, 1) P(14, R8_SINT, 1) P(20, R16_UNORM, 2) P(22, R16_SNORM, 2) P(23, R16_UINT, 2) P(24, R16_SINT, 2) P(25, R16_SFLOAT, 2)
    P(30, R8G8_UNORM, 2) P(31, R8G8_SRGB, 2) P(32, R8G8_SNORM, 2) P(33, R8G8_UINT, 2) P(34, R8G8_SINT, 2) P(40, R5G6B5_UNORM_PACK16, 2) P(41, R5G5B5A1_UNORM_PACK16, 2) P(42, R4G4B4A4_UNORM_PACK16, 2) P(43, A1R5G5B5_UNORM_PACK16, 2)
    P(53, R32_UINT, 4) P(54, R32_SINT, 4) P(55, R32_SFLOAT, 4) P(60, R16G16_UNORM, 4) P(62, R16G16_SNORM, 4) P(63, R16G16_UINT, 4) P(64, R16G16_SINT, 4) P(65, R16G16_SFLOAT, 4)
    P(70, R8G8B8A8_UNORM, 4) P(71, R8G8B8A8_SRGB, 4) P(72, R8G8B8A8_SNORM, 4) P(73, R8G8B8A8_UINT, 4) P(74, R8G8B8A8_SINT, 4) P(80, B8G8R8A8_UNORM, 4) P(81, B8G8R8A8_SRGB, 4)
    P(90, A2B10G10R10_UNORM_PACK32, 4) P(91, A2B10G10R10_UINT_PACK32, 4) P(92, B10G11R11_UFLOAT_PACK32, 4) P(93, E5B9G9R9_UFLOAT_PACK32, 4) P(94, A2R10G10B10_UNORM_PACK32, 4)
    P(103, R32G32_UINT, 8) P(104, R32G32_SINT, 8) P(105, R32G32_SFLOAT, 8) P(110, R16G16B16A16_UNORM, 8) P(112, R16G16B16A16_SNORM, 8) P(113, R16G16B16A16_UINT, 8) P(114, R16G16B16A16_SINT, 8) P(115, R16G16B16A16_SFLOAT, 8)
    P(123, R32G32B32A32_UINT, 16) P(124, R32G32B32A32_SINT, 16) P(125, R32G32B32A32_SFLOAT, 16)
    B(130, BC1_RGBA_UNORM, 8) B(131, BC1_RGBA_SRGB, 8) B(132, BC2_UNORM, 16) B(133, BC2_SRGB, 16) B(134, BC3_UNORM, 16) B(135, BC3_SRGB, 16) B(140, BC4_UNORM, 8) B(141, BC4_SNORM, 8) B(142, BC5_UNORM, 16) B(143, BC5_SNORM, 16)
    B(150, BC6H_SFLOAT, 16) B(151, BC6H_UFLOAT, 16) B(152, BC7_UNORM, 16) B(153, BC7_SRGB, 16)
    case 250: return {VK_FORMAT_D16_UNORM, 2, 1, D, false}; case 252: return {VK_FORMAT_D32_SFLOAT, 4, 1, D, false}; case 253: return {VK_FORMAT_S8_UINT, 1, 1, S, false};
    case 255: return {VK_FORMAT_D24_UNORM_S8_UINT, 4, 1, D | S, false}; case 260: return {VK_FORMAT_D32_SFLOAT_S8_UINT, 4, 1, D | S, false};
  }
#undef P
#undef B
  return {VK_FORMAT_UNDEFINED, 0, 1, 0, false};
}

bool storable(const Format &f, VkImageTiling tiling) {
  Device *d = device(); auto known = reinterpret_cast<PFN_vkGetPhysicalDeviceFormatProperties>(d->driver(d->instance, "vkGetPhysicalDeviceFormatProperties")); VkFormatProperties can; known(d->physical, f.format, &can);
  return (tiling == VK_IMAGE_TILING_OPTIMAL ? can.optimalTilingFeatures : can.linearTilingFeatures) & VK_FORMAT_FEATURE_STORAGE_IMAGE_BIT;
}
// Metal BGR10A2Unorm and RGB10A2Unorm have compatible 32-bit layouts.
// Lavapipe exposes only the latter for storage operations.
static bool canReverse(uint32_t metal, VkImageTiling tiling) {
  return metal == 94 && tiling == VK_IMAGE_TILING_OPTIMAL && storable(format(90), tiling);
}
static bool views(Texture *t) {
  Device *d = device(); const MXEMetalTexture &m = t->made; static const VkImageViewType types[] = {VK_IMAGE_VIEW_TYPE_1D, VK_IMAGE_VIEW_TYPE_1D_ARRAY, VK_IMAGE_VIEW_TYPE_2D, VK_IMAGE_VIEW_TYPE_2D_ARRAY, VK_IMAGE_VIEW_TYPE_2D, VK_IMAGE_VIEW_TYPE_CUBE, VK_IMAGE_VIEW_TYPE_CUBE_ARRAY, VK_IMAGE_VIEW_TYPE_3D, VK_IMAGE_VIEW_TYPE_2D_ARRAY};
  // Metal: zero 0, one 1, red 2, green 3, blue 4, alpha 5. Vulkan: identity 0, zero 1, one 2, red 3, ...
  auto part = [&](unsigned i) { uint8_t s = m.swizzle[i] > 5 ? uint8_t(2 + i) : m.swizzle[i]; if (t->format.alpha) s = s == 5 ? 2 : s >= 2 ? 0 : s; return VkComponentSwizzle(s + 1); };
  uint32_t faces = m.type == Cube || m.type == CubeArray ? 6 : 1; VkImageViewCreateInfo v{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO}; v.image = t->image; v.viewType = types[m.type]; v.format = t->format.format; v.components = {part(0), part(1), part(2), part(3)};
  // Some drivers support the packed RGB order for storage only. Restrict
  // each view to its own usage so Vulkan can validate both formats.
  VkImageViewUsageCreateInfo usage{VK_STRUCTURE_TYPE_IMAGE_VIEW_USAGE_CREATE_INFO};
  if (t->reverseStorage) { usage.usage = VK_IMAGE_USAGE_SAMPLED_BIT; v.pNext = &usage; }
  // A shader sees the depth of a texture that has depth and stencil.
  v.subresourceRange = {t->format.aspect & VK_IMAGE_ASPECT_DEPTH_BIT ? VkImageAspectFlags(VK_IMAGE_ASPECT_DEPTH_BIT) : t->format.aspect, m.first_mipmap, m.mipmaps, m.first_layer, m.layers * faces};
  if (!d->good(d->CreateImageView(d->device, &v, nullptr, &t->sampled))) return false; if (!(m.usage & Write)) return true;
  if (t->reverseStorage) {
    usage.usage = VK_IMAGE_USAGE_STORAGE_BIT;
    v.format = VK_FORMAT_A2B10G10R10_UNORM_PACK32;
  }
  v.components = {}; if (faces == 6) v.viewType = VK_IMAGE_VIEW_TYPE_2D_ARRAY; v.subresourceRange.levelCount = 1; return d->good(d->CreateImageView(d->device, &v, nullptr, &t->stored));
}

// Every texture stays in the one arrangement that allows everything, as Metal has no notion of others.
static bool arrange(Texture *t, VkImageLayout before) {
  Device *d = device(); return now([&](VkCommandBuffer c) { VkImageMemoryBarrier b{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER}; b.srcAccessMask = before == VK_IMAGE_LAYOUT_PREINITIALIZED ? VK_ACCESS_HOST_WRITE_BIT : 0; b.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT; b.oldLayout = before; b.newLayout = VK_IMAGE_LAYOUT_GENERAL; b.srcQueueFamilyIndex = b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED; b.image = t->image; b.subresourceRange = {t->format.aspect, 0, VK_REMAINING_MIP_LEVELS, 0, VK_REMAINING_ARRAY_LAYERS}; d->CmdPipelineBarrier(c, before == VK_IMAGE_LAYOUT_PREINITIALIZED ? VK_PIPELINE_STAGE_HOST_BIT : VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, nullptr, 0, nullptr, 1, &b); });
}
static Texture *texture(const MXEMetalTexture &m) {
  Device *d = device(); Format f = format(m.format); if (!d || d->lost || !f.format || m.type > D2SamplesArray || !m.width || !m.height || !m.depth || !m.mipmaps || !m.layers || m.width > 16384 || m.height > 16384 || m.depth > 2048 || m.mipmaps > 15 || m.layers > 2048) return nullptr;
  if (Texture *t = kept_texture(m)) { t->uses = 1; return t; }
  auto known = reinterpret_cast<PFN_vkGetPhysicalDeviceFormatProperties>(d->driver(d->instance, "vkGetPhysicalDeviceFormatProperties")); VkFormatProperties can; known(d->physical, f.format, &can);
  if (!(can.optimalTilingFeatures & VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT) && !(can.optimalTilingFeatures & VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT)) return nullptr;
  auto *t = new (std::nothrow) Texture; if (!t) return nullptr; t->format = f; t->made = m; t->made.first_mipmap = t->made.first_layer = 0; bool cube = m.type == Cube || m.type == CubeArray, color = f.aspect == VK_IMAGE_ASPECT_COLOR_BIT;
  VkImageCreateInfo i{VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO}; i.flags = (cube ? VK_IMAGE_CREATE_CUBE_COMPATIBLE_BIT : 0) | (color ? VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT : 0); i.imageType = m.type <= D1Array ? VK_IMAGE_TYPE_1D : m.type == D3 ? VK_IMAGE_TYPE_3D : VK_IMAGE_TYPE_2D; i.format = f.format; i.extent = {m.width, m.height, m.depth}; i.mipLevels = m.mipmaps; i.arrayLayers = m.layers * (cube ? 6 : 1);
  i.samples = VkSampleCountFlagBits(m.samples ? m.samples : 1); i.usage = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT | (m.usage & Write || (m.usage & Target && color && m.samples <= 1 && storable(f, VK_IMAGE_TILING_OPTIMAL)) ? VK_IMAGE_USAGE_STORAGE_BIT : 0) | (m.usage & Target || !color ? color ? VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT : VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT : 0);
  if ((m.usage & Write) && !(can.optimalTilingFeatures & VK_FORMAT_FEATURE_STORAGE_IMAGE_BIT)) {
    if (!canReverse(m.format, i.tiling)) {
      delete t;
      return nullptr;
    }
    t->reverseStorage = true;
    i.flags |= VK_IMAGE_CREATE_EXTENDED_USAGE_BIT;
  }
  if (!d->good(d->CreateImage(d->device, &i, nullptr, &t->image))) { release(t); return nullptr; } VkMemoryRequirements r; d->GetImageMemoryRequirements(d->device, t->image, &r); int k = d->kind(r.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT); if (k < 0) k = d->kind(r.memoryTypeBits, 0);
  if (k < 0 || (!take(uint32_t(k), r.size, r.alignment, false, t->piece) && !(drop_kept() && take(uint32_t(k), r.size, r.alignment, false, t->piece))) || !d->good(d->BindImageMemory(d->device, t->image, t->piece.memory, t->piece.offset)) || !views(t)) { release(t); return nullptr; }
  if (!arrange(t, VK_IMAGE_LAYOUT_UNDEFINED)) { destroy(t); return nullptr; } return t;
}

// ---- Textures in the memory of a buffer. Both see the same pixels, nothing is copied.
static VkImageCreateInfo row_by_row(const MXEMetalTexture &m, const Format &f, uint32_t width) {
  VkImageCreateInfo i{VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO}; i.flags = VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT; i.imageType = VK_IMAGE_TYPE_2D; i.format = f.format; i.extent = {width, m.height, 1}; i.mipLevels = i.arrayLayers = 1; i.samples = VK_SAMPLE_COUNT_1_BIT; i.tiling = VK_IMAGE_TILING_LINEAR; i.initialLayout = VK_IMAGE_LAYOUT_PREINITIALIZED;
  i.usage = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT | (m.usage & Write || (m.usage & Target && storable(f, VK_IMAGE_TILING_LINEAR)) ? VK_IMAGE_USAGE_STORAGE_BIT : 0) | (m.usage & Target ? VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT : 0); return i;
}
// A shared placement heap can expose the same bytes as a float 3D image.
// Metal publishes only the row stride for a buffer-backed texture. Reject
// drivers that insert hidden padding between planes rather than changing
// the reported dimensions or aliasing a separate copy of the pixels.
static uint64_t volume(const MXEMetalTexture &m, Buffer *storage, MXEMetalVolume &layout) {
  Device *d = device();
  if (d->lost || d->card || m.type != D3 || (m.format != 115 && m.format != 125) ||
      !m.width || !m.height || !m.depth || m.width > 2048 || m.height > 2048 || m.depth > 2048 ||
      m.mipmaps != 1 || m.layers != 1 || m.samples != 1 || !m.usage || (m.usage & ~(Read | Write))) return 0;
  Format f = format(m.format);
  if (uint64_t(m.width) * m.height * m.depth * f.block > (1ull << 30)) return 0;
  VkImageCreateInfo i = row_by_row(m, f, m.width);
  i.imageType = VK_IMAGE_TYPE_3D;
  i.extent.depth = m.depth;
  i.flags |= VK_IMAGE_CREATE_ALIAS_BIT;
  auto query = reinterpret_cast<PFN_vkGetPhysicalDeviceImageFormatProperties>(
      d->driver(d->instance, "vkGetPhysicalDeviceImageFormatProperties"));
  VkImageFormatProperties limits;
  if (!query || query(d->physical, i.format, i.imageType, i.tiling, i.usage, i.flags, &limits) != VK_SUCCESS ||
      m.width > limits.maxExtent.width || m.height > limits.maxExtent.height ||
      m.depth > limits.maxExtent.depth) return 0;

  VkImage image = VK_NULL_HANDLE;
  if (!d->good(d->CreateImage(d->device, &i, nullptr, &image))) return 0;
  VkMemoryRequirements r;
  d->GetImageMemoryRequirements(d->device, image, &r);
  VkImageSubresource sub{VK_IMAGE_ASPECT_COLOR_BIT, 0, 0};
  VkSubresourceLayout l{};
  d->GetImageSubresourceLayout(d->device, image, &sub, &l);
  if (l.offset || l.rowPitch < uint64_t(m.width) * f.block || l.rowPitch > r.size / m.height ||
      l.depthPitch != l.rowPitch * m.height || l.depthPitch > r.size / m.depth) {
    d->DestroyImage(d->device, image, nullptr);
    return 0;
  }
  layout.row = l.rowPitch;
  if (!storage) {
    layout.bytes = r.size;
    layout.alignment = r.alignment;
    d->DestroyImage(d->device, image, nullptr);
    return 1;
  }
  if (layout.offset > storage->bytes || layout.bytes > storage->bytes - layout.offset ||
      r.size > layout.bytes || (storage->start + layout.offset) % r.alignment ||
      !(r.memoryTypeBits >> storage->kind & 1) || !clear_now(storage)) {
    d->DestroyImage(d->device, image, nullptr);
    return 0;
  }
  auto *t = new (std::nothrow) Texture;
  if (!t) { d->DestroyImage(d->device, image, nullptr); return 0; }
  t->image = image;
  t->format = f;
  t->made = m;
  t->tiling = i.tiling;
  if (!d->good(d->BindImageMemory(d->device, image, storage->memory, storage->start + layout.offset)) ||
      !views(t) || !arrange(t, i.initialLayout)) { release(t); return 0; }
  return uint64_t(t);
}
static uint64_t row_of(VkImage i) { Device *d = device(); VkImageSubresource s{VK_IMAGE_ASPECT_COLOR_BIT, 0, 0}; VkSubresourceLayout l{}; d->GetImageSubresourceLayout(d->device, i, &s, &l); return l.rowPitch; }
static Texture *inside(Buffer *b, const MXEMetalTexture &m, uint64_t offset, uint64_t row) {
  Device *d = device(); Format f = format(m.format); if (!d || d->lost || f.aspect != VK_IMAGE_ASPECT_COLOR_BIT || f.side != 1 || m.type != D2 || !m.width || !m.height || m.width > 16384 || m.height > 16384 || m.mipmaps != 1 || m.layers != 1 || m.samples > 1) return nullptr;
  uint64_t least = uint64_t(m.width) * f.block; if (row < least || row % f.block || offset > b->bytes || row * (m.height - 1) + least > b->bytes - offset) return nullptr;
  if (d->card) { if (offset % f.block) return nullptr; Texture *t = texture(m); if (t) { t->home = b; t->home_offset = offset; t->home_row = row; } return t; }
  if ((m.usage & Write) && !storable(f, VK_IMAGE_TILING_LINEAR)) return nullptr;
  auto *t = new (std::nothrow) Texture; if (!t) return nullptr; t->format = f; t->made = m; t->made.first_mipmap = t->made.first_layer = 0; t->tiling = VK_IMAGE_TILING_LINEAR;
  VkImageCreateInfo i = row_by_row(m, f, m.width); if (!d->good(d->CreateImage(d->device, &i, nullptr, &t->image))) { release(t); return nullptr; }
  if (row_of(t->image) != row) {
    // The rows are longer than this device makes them itself. If it cannot be told so, the picture gets the unused end of its rows as well.
    d->DestroyImage(d->device, t->image, nullptr); t->image = 0; VkResult r = VK_ERROR_UNKNOWN;
    if (d->explicit_rows) { VkSubresourceLayout l{}; l.rowPitch = row; VkImageDrmFormatModifierExplicitCreateInfoEXT x{VK_STRUCTURE_TYPE_IMAGE_DRM_FORMAT_MODIFIER_EXPLICIT_CREATE_INFO_EXT, nullptr, 0, 1, &l}; VkImageCreateInfo e = i; e.tiling = VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT; e.pNext = &x; e.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED; r = d->CreateImage(d->device, &e, nullptr, &t->image); if (r) t->image = 0; else i.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED; }
    if (r) { i = row_by_row(m, f, uint32_t(row / f.block)); if (!d->good(d->CreateImage(d->device, &i, nullptr, &t->image)) || row_of(t->image) != row) { release(t); return nullptr; } }
  }
  VkMemoryRequirements r; d->GetImageMemoryRequirements(d->device, t->image, &r); if (m.usage & Target && r.size > b->room - offset && !(t->drawn = texture(m))) { release(t); return nullptr; }
  if ((b->start + offset) % r.alignment || !(r.memoryTypeBits >> b->kind & 1) || !d->good(d->BindImageMemory(d->device, t->image, b->memory, b->start + offset)) || !views(t) || !arrange(t, i.initialLayout)) { release(t); return nullptr; } return t;
}
static uint64_t rows(uint32_t metal) {
  Device *d = device(); Format f = format(metal); if (d && d->card) return 16; if (!d || f.aspect != VK_IMAGE_ASPECT_COLOR_BIT || f.side != 1) return 256; MXEMetalTexture m{}; m.height = 1; VkImageCreateInfo i = row_by_row(m, f, 1); VkImage x; if (!d->good(d->CreateImage(d->device, &i, nullptr, &x))) return 256;
  VkMemoryRequirements r; d->GetImageMemoryRequirements(d->device, x, &r); uint64_t n = row_of(x); d->DestroyImage(d->device, x, nullptr); return n > r.alignment ? n : r.alignment; // programs use it for the place in the buffer as well
}
static Texture *view(Texture *p, const MXEMetalTexture &m) {
  Format f = format(m.format); uint32_t faces = m.type == Cube || m.type == CubeArray ? 6 : 1, of = p->made.type == Cube || p->made.type == CubeArray ? 6 : 1; if (!f.format || f.block != p->format.block || m.type > D2SamplesArray || !m.mipmaps || !m.layers || m.first_mipmap + m.mipmaps > p->made.mipmaps || m.first_layer + m.layers * faces > p->made.layers * of) return nullptr;
  // A mutable RGB image can acquire a BGR view after allocation.
  bool reverse = p->reverseStorage;
  if (m.format != p->made.format && (p->made.usage & Write)) {
    reverse = !storable(f, p->tiling);
    if (reverse && !canReverse(m.format, p->tiling)) return nullptr;
  }
  auto *t = new (std::nothrow) Texture; if (!t) return nullptr; t->image = p->image; t->parent = p; t->tiling = p->tiling; t->reverseStorage = reverse; p->uses++; t->format = f; t->made = m; t->made.usage = p->made.usage; t->made.first_mipmap += p->made.first_mipmap; t->made.first_layer += p->made.first_layer; if (!views(t) || (p->drawn && !(t->drawn = view(p->drawn, m)))) { release(t); return nullptr; } return t;
}
int whole_numbers(VkFormat f) {
  switch (f) {
    case VK_FORMAT_R8_UINT: case VK_FORMAT_R16_UINT: case VK_FORMAT_R32_UINT: case VK_FORMAT_R8G8_UINT: case VK_FORMAT_R16G16_UINT: case VK_FORMAT_R32G32_UINT: case VK_FORMAT_R8G8B8A8_UINT: case VK_FORMAT_R16G16B16A16_UINT: case VK_FORMAT_R32G32B32A32_UINT: case VK_FORMAT_A2B10G10R10_UINT_PACK32: return 1;
    case VK_FORMAT_R8_SINT: case VK_FORMAT_R16_SINT: case VK_FORMAT_R32_SINT: case VK_FORMAT_R8G8_SINT: case VK_FORMAT_R16G16_SINT: case VK_FORMAT_R32G32_SINT: case VK_FORMAT_R8G8B8A8_SINT: case VK_FORMAT_R16G16B16A16_SINT: case VK_FORMAT_R32G32B32A32_SINT: return 2;
    default: return 0;
  }
}
VkImageView target(Texture *t, uint32_t mipmap, uint32_t layer, uint32_t layers) {
  Device *d = device(); layers = layers ? layers : 1; const MXEMetalTexture &m = t->made; if (mipmap >= m.mipmaps || layer + layers > (m.type == D3 ? 1 : m.layers * (m.type == Cube || m.type == CubeArray ? 6 : 1))) return 0; std::lock_guard<std::mutex> one(t->lock); VkImageView &v = t->targets[uint64_t(mipmap) << 48 | uint64_t(layer) << 24 | layers]; if (v) return v;
  VkImageViewCreateInfo i{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO}; i.image = t->image; i.viewType = layers > 1 ? VK_IMAGE_VIEW_TYPE_2D_ARRAY : m.type <= D1Array ? VK_IMAGE_VIEW_TYPE_1D : VK_IMAGE_VIEW_TYPE_2D; i.format = t->format.format; i.subresourceRange = {t->format.aspect, m.first_mipmap + mipmap, 1, m.first_layer + layer, layers};
  VkImageViewUsageCreateInfo usage{VK_STRUCTURE_TYPE_IMAGE_VIEW_USAGE_CREATE_INFO};
  if (t->reverseStorage) { usage.usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT; i.pNext = &usage; }
  return d->good(d->CreateImageView(d->device, &i, nullptr, &v)) ? v : v = 0;
}
void release(Texture *t) {
  if (--t->uses) return; t->home = nullptr; t->home_offset = t->home_row = 0; if (!keep(t)) destroy(t);
}
void destroy(Texture *t) {
  Device *d = device(); if (t->drawn) release(t->drawn); for (auto &x : t->targets) if (x.second) d->DestroyImageView(d->device, x.second, nullptr); if (t->sampled) d->DestroyImageView(d->device, t->sampled, nullptr); if (t->stored) d->DestroyImageView(d->device, t->stored, nullptr); if (t->parent) release(t->parent); else { if (t->image) d->DestroyImage(d->device, t->image, nullptr); give(t->piece); } delete t;
}

static bool copy(Texture *t, const MXEMetalRegion &r, bool in) {
  const Format &f = t->format; const MXEMetalTexture &m = t->made; if (r.mipmap >= m.mipmaps || !r.width || !r.height || !r.depth || !r.bytes) return false; auto side = [&](uint32_t whole) { return whole >> r.mipmap ? whole >> r.mipmap : 1; };
  if (uint64_t(r.x) + r.width > side(m.width) || uint64_t(r.y) + r.height > side(m.height) || uint64_t(r.z) + r.depth > side(m.depth) || r.layer >= m.layers * (m.type == Cube || m.type == CubeArray ? 6 : 1)) return false;
  uint64_t across = (r.width + f.side - 1) / f.side, down = (r.height + f.side - 1) / f.side, row = across * f.block, given = r.row ? r.row : row, image = r.image ? r.image : given * down; if (given < row) return false;
  if (Texture *b = beside(t)) { if (!b->home->contents) return false; for (uint64_t y = 0; y < down; y++) { char *ours = static_cast<char *>(b->home->contents) + b->home_offset + (r.y + y) * b->home_row + uint64_t(r.x) * f.block, *theirs = static_cast<char *>(r.bytes) + y * given; if (in) memcpy(ours, theirs, row); else memcpy(theirs, ours, row); } return true; }
  Buffer *b = buffer(row * down * r.depth); if (!b) return false; auto each = [&](auto use) { for (uint64_t z = 0; z < r.depth; z++) for (uint64_t y = 0; y < down; y++) use(static_cast<char *>(b->contents) + (z * down + y) * row, static_cast<char *>(r.bytes) + z * image + y * given); };
  if (in) each([&](char *ours, char *theirs) { memcpy(ours, theirs, row); }); VkBufferImageCopy c{}; c.imageSubresource = {f.aspect & VK_IMAGE_ASPECT_DEPTH_BIT ? VkImageAspectFlags(VK_IMAGE_ASPECT_DEPTH_BIT) : f.aspect, m.first_mipmap + r.mipmap, m.first_layer + r.layer, 1}; c.imageOffset = {int32_t(r.x), int32_t(r.y), int32_t(r.z)}; c.imageExtent = {r.width, r.height, r.depth};
  Device *d = device(); bool ok = now([&](VkCommandBuffer v) { if (in) d->CmdCopyBufferToImage(v, b->buffer, t->image, VK_IMAGE_LAYOUT_GENERAL, 1, &c); else d->CmdCopyImageToBuffer(v, t->image, VK_IMAGE_LAYOUT_GENERAL, b->buffer, 1, &c); });
  if (ok && !in) each([&](char *ours, char *theirs) { memcpy(theirs, ours, row); }); release(b); return ok;
}

static Sampler *sampler(const MXEMetalSampler &m) {
  Device *d = device(); if (!d || d->lost) return nullptr; auto *s = new (std::nothrow) Sampler; if (!s) return nullptr;
  // Metal: clamp 0, mirror and clamp 1, repeat 2, mirror 3, clear 4, border 5.
  static const VkSamplerAddressMode modes[] = {VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE, VK_SAMPLER_ADDRESS_MODE_MIRROR_CLAMP_TO_EDGE, VK_SAMPLER_ADDRESS_MODE_REPEAT, VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT, VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER, VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER}; auto mode = [&](uint32_t v) { return modes[v < 6 ? v : 0]; }; auto clears = [&](uint32_t v) { return v == 4; };
  VkSamplerCreateInfo i{VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO}; i.minFilter = VkFilter(m.min & 1); i.magFilter = VkFilter(m.mag & 1); i.mipmapMode = m.mip == 2 ? VK_SAMPLER_MIPMAP_MODE_LINEAR : VK_SAMPLER_MIPMAP_MODE_NEAREST; i.addressModeU = mode(m.s); i.addressModeV = mode(m.t); i.addressModeW = mode(m.r); i.minLod = m.least; i.maxLod = m.mip ? m.most : m.least;
  i.borderColor = clears(m.s) || clears(m.t) || clears(m.r) || !m.border ? VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK : m.border == 1 ? VK_BORDER_COLOR_FLOAT_OPAQUE_BLACK : VK_BORDER_COLOR_FLOAT_OPAQUE_WHITE; i.unnormalizedCoordinates = m.unnormalized != 0;
  // `compare` only counts for functions that compare, and those are not there yet. In Vulkan it would change what all others read.
  if (m.unnormalized) { i.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST; i.minLod = i.maxLod = 0; i.magFilter = i.minFilter; } else if (m.anisotropy > 1) { i.anisotropyEnable = VK_TRUE; i.maxAnisotropy = float(m.anisotropy > 16 ? 16 : m.anisotropy); }
  if (!d->good(d->CreateSampler(d->device, &i, nullptr, &s->sampler))) { delete s; return nullptr; } return s;
}
void release(Sampler *s) { Device *d = device(); d->DestroySampler(d->device, s->sampler, nullptr); delete s; }
Texture *nothing(const char *shape, char kind) {
  static std::mutex lock; static std::map<std::string, Texture *> all; std::lock_guard<std::mutex> one(lock); Texture *&t = all[std::string(1, kind) + shape]; if (t) return t; auto has = [&](const char *x) { return strstr(shape, x) != nullptr; }; bool many = has("_array");
  uint32_t type = has("1d") ? many ? D1Array : D1 : has("3d") ? D3 : has("cube") ? many ? CubeArray : Cube : has("_ms") ? many ? D2SamplesArray : D2Samples : many ? D2Array : D2; return t = texture({type, has("depth") ? 252u : kind == 'f' ? 70u : kind == 'u' ? 73u : 74u, 1, 1, 1, 1, has("_ms") ? 4u : 1u, 1, has("_ms") ? 1u : 3u, 0, 0, {2, 3, 4, 5}});
}
Sampler *plain_sampler() { static Sampler *s = sampler({0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1000}); return s; }
Sampler *fixed_sampler(uint64_t v) {
  // Bits: s, t, r 3 each, mag 2, min 2, mip 2, pixel coordinates 1, compare 4, anisotropy 4, least and largest mipmap as
  // halves. Modes: clear 0, clamp 1, repeat 2, mirror 3, border 4. Compare: less, less or equal, greater, greater or
  // equal, equal, not equal, always from 1 on, 8 is none.
  static const uint32_t modes[] = {4, 0, 2, 3, 5, 0, 0, 0}, compares[] = {0, 1, 3, 4, 6, 2, 5, 7, 0, 0, 0, 0, 0, 0, 0, 0}; auto mode = [&](int at) { return modes[v >> at & 7]; }; auto half = [&](int at) { uint32_t h = v >> at & 0xffff, e = h >> 10 & 31; return e ? float(1024 + (h & 1023)) * float(1u << e) / float(1 << 25) : 0; }; static std::mutex lock; static std::map<uint64_t, Sampler *> all; std::lock_guard<std::mutex> one(lock); Sampler *&s = all[v];
  if (!s) s = sampler({uint32_t(v >> 11 & 1), uint32_t(v >> 9 & 1), uint32_t(v >> 13 & 3), mode(0), mode(3), mode(6), 0, compares[v >> 16 & 15], uint32_t((v >> 20 & 15) + 1), uint32_t(v >> 15 & 1), half(24), half(40)}); return s;
}
}  // namespace metal

using namespace metal;
uint64_t metal_commands(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d);  // commands.cpp
extern "C" uint64_t mxe_metal(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t e, uint64_t) {
  Device *d = device(); if (!d) return 0;
  switch (call) {
    case MXE_METAL_OPEN: return !d->lost;
    case MXE_METAL_COMPILE: mxe_msl_compile(reinterpret_cast<const MXESource *>(a), reinterpret_cast<MXECompiled *>(b)); return 1;
    case MXE_METAL_COMPILED_FREE: mxe_msl_free(reinterpret_cast<MXECompiled *>(a)); return 1;
    case MXE_METAL_NAME: if (c) { auto n = reinterpret_cast<uint32_t *>(c); n[0] = d->vendor; n[1] = d->model; n[2] = d->apart; } if (b) { strncpy(reinterpret_cast<char *>(a), d->name, b - 1); reinterpret_cast<char *>(a)[b - 1] = 0; } return 1;
    case MXE_METAL_BUFFER: { auto *m = reinterpret_cast<MXEMetalBuffer *>(a); Buffer *x = buffer(m->bytes, m->contents, false, b == 2); if (x) { m->contents = x->contents; m->address = x->address; } return uint64_t(x); }
    case MXE_METAL_TEXTURE: return uint64_t(texture(*reinterpret_cast<const MXEMetalTexture *>(a)));
    case MXE_METAL_INSIDE: { auto *x = of<Buffer>(a, Kind::Buffer); return x && clear_now(x) ? uint64_t(inside(x, *reinterpret_cast<const MXEMetalTexture *>(b), c, e)) : 0; }
    case MXE_METAL_VOLUME: {
      auto *storage = of<Buffer>(c, Kind::Buffer);
      if ((c && !storage) || !b || !e) return 0;
      return volume(*reinterpret_cast<const MXEMetalTexture *>(b), storage, *reinterpret_cast<MXEMetalVolume *>(e));
    }
    case MXE_METAL_ROWS: return rows(uint32_t(a));
    case MXE_METAL_VIEW: { auto *t = of<Texture>(a, Kind::Texture); return t ? uint64_t(view(t, *reinterpret_cast<const MXEMetalTexture *>(b))) : 0; }
    case MXE_METAL_SAMPLER: return uint64_t(sampler(*reinterpret_cast<const MXEMetalSampler *>(a)));
    case MXE_METAL_COPY_IN: case MXE_METAL_COPY_OUT: { auto *t = of<Texture>(a, Kind::Texture); return t && copy(t, *reinterpret_cast<const MXEMetalRegion *>(b), call == MXE_METAL_COPY_IN); }
    case MXE_METAL_FREE:
      if (auto *x = of<Buffer>(a, Kind::Buffer)) release(x); else if (auto *t = of<Texture>(a, Kind::Texture)) release(t); else if (auto *s = of<Sampler>(a, Kind::Sampler)) release(s); else return metal_commands(call, a, b, c, e); return 1;
  }
  return metal_commands(call, a, b, c, e);
}
