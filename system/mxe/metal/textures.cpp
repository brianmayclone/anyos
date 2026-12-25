#include "device.h"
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

static bool views(Texture *t) {
  Device *d = device(); const MXEMetalTexture &m = t->made; static const VkImageViewType types[] = {VK_IMAGE_VIEW_TYPE_1D, VK_IMAGE_VIEW_TYPE_1D_ARRAY, VK_IMAGE_VIEW_TYPE_2D, VK_IMAGE_VIEW_TYPE_2D_ARRAY, VK_IMAGE_VIEW_TYPE_2D, VK_IMAGE_VIEW_TYPE_CUBE, VK_IMAGE_VIEW_TYPE_CUBE_ARRAY, VK_IMAGE_VIEW_TYPE_3D, VK_IMAGE_VIEW_TYPE_2D_ARRAY};
  // Metal: zero 0, one 1, red 2, green 3, blue 4, alpha 5. Vulkan: identity 0, zero 1, one 2, red 3, ...
  auto part = [&](unsigned i) { uint8_t s = m.swizzle[i] > 5 ? uint8_t(2 + i) : m.swizzle[i]; if (t->format.alpha) s = s == 5 ? 2 : s >= 2 ? 0 : s; return VkComponentSwizzle(s + 1); };
  uint32_t faces = m.type == Cube || m.type == CubeArray ? 6 : 1; VkImageViewCreateInfo v{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO}; v.image = t->image; v.viewType = types[m.type]; v.format = t->format.format; v.components = {part(0), part(1), part(2), part(3)};
  // A shader sees the depth of a texture that has depth and stencil.
  v.subresourceRange = {t->format.aspect & VK_IMAGE_ASPECT_DEPTH_BIT ? VkImageAspectFlags(VK_IMAGE_ASPECT_DEPTH_BIT) : t->format.aspect, m.first_mipmap, m.mipmaps, m.first_layer, m.layers * faces};
  if (!d->good(d->CreateImageView(d->device, &v, nullptr, &t->sampled))) return false; if (!(m.usage & Write)) return true;
  v.components = {}; if (faces == 6) v.viewType = VK_IMAGE_VIEW_TYPE_2D_ARRAY; v.subresourceRange.levelCount = 1; return d->good(d->CreateImageView(d->device, &v, nullptr, &t->stored));
}

static Texture *texture(const MXEMetalTexture &m) {
  Device *d = device(); Format f = format(m.format); if (!d || d->lost || !f.format || m.type > D2SamplesArray || !m.width || !m.height || !m.depth || !m.mipmaps || !m.layers || m.width > 16384 || m.height > 16384 || m.depth > 2048 || m.mipmaps > 15 || m.layers > 2048) return nullptr;
  auto known = reinterpret_cast<PFN_vkGetPhysicalDeviceFormatProperties>(vk_icdGetInstanceProcAddr(d->instance, "vkGetPhysicalDeviceFormatProperties")); VkFormatProperties can; known(d->physical, f.format, &can);
  if (!(can.optimalTilingFeatures & VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT) && !(can.optimalTilingFeatures & VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT)) return nullptr;
  auto *t = new (std::nothrow) Texture; if (!t) return nullptr; t->format = f; t->made = m; t->made.first_mipmap = t->made.first_layer = 0; bool cube = m.type == Cube || m.type == CubeArray, color = f.aspect == VK_IMAGE_ASPECT_COLOR_BIT;
  VkImageCreateInfo i{VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO}; i.flags = (cube ? VK_IMAGE_CREATE_CUBE_COMPATIBLE_BIT : 0) | (color ? VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT : 0); i.imageType = m.type <= D1Array ? VK_IMAGE_TYPE_1D : m.type == D3 ? VK_IMAGE_TYPE_3D : VK_IMAGE_TYPE_2D; i.format = f.format; i.extent = {m.width, m.height, m.depth}; i.mipLevels = m.mipmaps; i.arrayLayers = m.layers * (cube ? 6 : 1);
  i.samples = VkSampleCountFlagBits(m.samples ? m.samples : 1); i.usage = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT | (m.usage & Write ? VK_IMAGE_USAGE_STORAGE_BIT : 0) | (m.usage & Target || !color ? color ? VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT : VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT : 0);
  if (!d->good(d->CreateImage(d->device, &i, nullptr, &t->image))) { release(t); return nullptr; } VkMemoryRequirements r; d->GetImageMemoryRequirements(d->device, t->image, &r); int k = d->kind(r.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT); if (k < 0) k = d->kind(r.memoryTypeBits, 0);
  VkMemoryAllocateInfo a{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, r.size, uint32_t(k)}; if (k < 0 || !d->good(d->AllocateMemory(d->device, &a, nullptr, &t->memory)) || !d->good(d->BindImageMemory(d->device, t->image, t->memory, 0)) || !views(t)) { release(t); return nullptr; }
  // Every texture stays in the one arrangement that allows everything, as Metal has no notion of others.
  bool ok = now([&](VkCommandBuffer c) { VkImageMemoryBarrier b{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER}; b.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT; b.newLayout = VK_IMAGE_LAYOUT_GENERAL; b.srcQueueFamilyIndex = b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED; b.image = t->image; b.subresourceRange = {f.aspect, 0, VK_REMAINING_MIP_LEVELS, 0, VK_REMAINING_ARRAY_LAYERS}; d->CmdPipelineBarrier(c, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0, nullptr, 0, nullptr, 1, &b); });
  if (!ok) { release(t); return nullptr; } return t;
}
static Texture *view(Texture *p, const MXEMetalTexture &m) {
  Format f = format(m.format); uint32_t faces = m.type == Cube || m.type == CubeArray ? 6 : 1, of = p->made.type == Cube || p->made.type == CubeArray ? 6 : 1; if (!f.format || f.block != p->format.block || m.type > D2SamplesArray || !m.mipmaps || !m.layers || m.first_mipmap + m.mipmaps > p->made.mipmaps || m.first_layer + m.layers * faces > p->made.layers * of) return nullptr;
  auto *t = new (std::nothrow) Texture; if (!t) return nullptr; t->image = p->image; t->parent = p; p->uses++; t->format = f; t->made = m; t->made.usage = p->made.usage; t->made.first_mipmap += p->made.first_mipmap; t->made.first_layer += p->made.first_layer; if (!views(t)) { release(t); return nullptr; } return t;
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
  VkImageViewCreateInfo i{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO}; i.image = t->image; i.viewType = layers > 1 ? VK_IMAGE_VIEW_TYPE_2D_ARRAY : m.type <= D1Array ? VK_IMAGE_VIEW_TYPE_1D : VK_IMAGE_VIEW_TYPE_2D; i.format = t->format.format; i.subresourceRange = {t->format.aspect, m.first_mipmap + mipmap, 1, m.first_layer + layer, layers}; return d->good(d->CreateImageView(d->device, &i, nullptr, &v)) ? v : v = 0;
}
void release(Texture *t) {
  if (--t->uses) return; Device *d = device(); for (auto &x : t->targets) if (x.second) d->DestroyImageView(d->device, x.second, nullptr); if (t->sampled) d->DestroyImageView(d->device, t->sampled, nullptr); if (t->stored) d->DestroyImageView(d->device, t->stored, nullptr); if (t->parent) release(t->parent); else { if (t->image) d->DestroyImage(d->device, t->image, nullptr); if (t->memory) d->FreeMemory(d->device, t->memory, nullptr); } delete t;
}

static bool copy(Texture *t, const MXEMetalRegion &r, bool in) {
  const Format &f = t->format; const MXEMetalTexture &m = t->made; if (r.mipmap >= m.mipmaps || !r.width || !r.height || !r.depth || !r.bytes) return false; auto side = [&](uint32_t whole) { return whole >> r.mipmap ? whole >> r.mipmap : 1; };
  if (uint64_t(r.x) + r.width > side(m.width) || uint64_t(r.y) + r.height > side(m.height) || uint64_t(r.z) + r.depth > side(m.depth) || r.layer >= m.layers * (m.type == Cube || m.type == CubeArray ? 6 : 1)) return false;
  uint64_t across = (r.width + f.side - 1) / f.side, down = (r.height + f.side - 1) / f.side, row = across * f.block, given = r.row ? r.row : row, image = r.image ? r.image : given * down; if (given < row) return false;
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
  i.borderColor = clears(m.s) || clears(m.t) || clears(m.r) || !m.border ? VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK : m.border == 1 ? VK_BORDER_COLOR_FLOAT_OPAQUE_BLACK : VK_BORDER_COLOR_FLOAT_OPAQUE_WHITE; i.compareEnable = m.compare != 0; i.compareOp = VkCompareOp(m.compare & 7); i.unnormalizedCoordinates = m.unnormalized != 0;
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
    case MXE_METAL_NAME: if (b) { strncpy(reinterpret_cast<char *>(a), d->name, b - 1); reinterpret_cast<char *>(a)[b - 1] = 0; } return 1;
    case MXE_METAL_BUFFER: { auto *m = reinterpret_cast<MXEMetalBuffer *>(a); Buffer *x = buffer(m->bytes); if (x) { m->contents = x->contents; m->address = x->address; } return uint64_t(x); }
    case MXE_METAL_TEXTURE: return uint64_t(texture(*reinterpret_cast<const MXEMetalTexture *>(a)));
    case MXE_METAL_VIEW: { auto *t = of<Texture>(a, Kind::Texture); return t ? uint64_t(view(t, *reinterpret_cast<const MXEMetalTexture *>(b))) : 0; }
    case MXE_METAL_SAMPLER: return uint64_t(sampler(*reinterpret_cast<const MXEMetalSampler *>(a)));
    case MXE_METAL_COPY_IN: case MXE_METAL_COPY_OUT: { auto *t = of<Texture>(a, Kind::Texture); return t && copy(t, *reinterpret_cast<const MXEMetalRegion *>(b), call == MXE_METAL_COPY_IN); }
    case MXE_METAL_FREE:
      if (auto *x = of<Buffer>(a, Kind::Buffer)) release(x); else if (auto *t = of<Texture>(a, Kind::Texture)) release(t); else if (auto *s = of<Sampler>(a, Kind::Sampler)) release(s); else return metal_commands(call, a, b, c, e); return 1;
  }
  return metal_commands(call, a, b, c, e);
}
