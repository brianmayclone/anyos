// Command buffers. Each draw and each kernel brings its whole state along.
#include "air.h"
#include "pipelines.h"
#include "copied.h"
#include <algorithm>
#include <new>
#include <string.h>

namespace metal {
struct Commands : Object {
  Commands() : Object(Kind::Commands) {}
  std::vector<std::pair<uint64_t, VkEvent>> marks;
  VkCommandPool pool = 0; VkCommandBuffer buffer = 0; VkFence fence = 0; std::vector<VkDescriptorPool> sets; std::vector<Buffer *> memory; uint64_t used = 0; bool drawing = false, sent = false, broken = false; uint32_t width = 0, height = 0; VkImageView targets[8]{}; MXEMetalPass pass{}; bool tiles = false; std::vector<Buffer *> fresh; Beside beside;  // the open pass; a kernel gets its targets
};
static const uint64_t CHUNK = 1 << 20;

static void release(Commands *c) {
  Device *d = device(); if (c->sent && !d->lost) d->WaitForFences(d->device, 1, &c->fence, VK_TRUE, UINT64_MAX); for (Buffer *b : c->memory) release(b); for (auto p : c->sets) d->DestroyDescriptorPool(d->device, p, nullptr); if (c->fence) d->DestroyFence(d->device, c->fence, nullptr); if (c->pool) d->DestroyCommandPool(d->device, c->pool, nullptr);
  for (const auto &mark : c->marks) d->DestroyEvent(d->device, mark.second, nullptr);
  delete c;
}
static Commands *commands() {
  Device *d = device(); if (d->lost) return nullptr; auto *c = new (std::nothrow) Commands; if (!c) return nullptr; VkCommandPoolCreateInfo p{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO}; p.queueFamilyIndex = d->family; VkFenceCreateInfo f{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}; VkCommandBufferBeginInfo b{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}; b.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
  bool ok = d->good(d->CreateCommandPool(d->device, &p, nullptr, &c->pool)) && d->good(d->CreateFence(d->device, &f, nullptr, &c->fence)); VkCommandBufferAllocateInfo a{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, nullptr, c->pool, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}; ok = ok && d->good(d->AllocateCommandBuffers(d->device, &a, &c->buffer)) && d->good(d->BeginCommandBuffer(c->buffer, &b)); if (!ok) { release(c); return nullptr; } barrier(c->buffer); return c;
}
/// Memory that lives as long as the commands.
static bool take(Commands *c, uint64_t bytes, MXEMetalSlot &s) {
  uint64_t at = (c->used + 255) & ~255ull; if (c->memory.empty() || at + bytes > c->memory.back()->bytes) { Buffer *b = buffer(std::max(CHUNK, bytes)); if (!b) return false; c->memory.push_back(b); at = 0; } c->used = at + bytes; s = {uint64_t(c->memory.back()), at}; return true;
}
static uint64_t address(const MXEMetalSlot &s) { auto *b = of<Buffer>(s.object, Kind::Buffer); return b && s.offset < b->bytes ? b->address + s.offset : 0; }
/// The commands use this buffer.
static void note(Commands *c, const MXEMetalSlot &s) { auto *b = of<Buffer>(s.object, Kind::Buffer); if (!b) return; c->beside.uses(b); if (b->fresh) c->fresh.push_back(b); }
static char *contents(const MXEMetalSlot &s) { return static_cast<char *>(reinterpret_cast<Buffer *>(s.object)->contents) + s.offset; }

static VkDescriptorSet describe(Commands *c, Stage &s, const MXEMetalStage &given) {
  Device *d = device(); VkDescriptorSet set = 0; VkDescriptorSetAllocateInfo a{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO}; a.descriptorSetCount = 1; a.pSetLayouts = &s.set; if (!c->sets.empty()) { a.descriptorPool = c->sets.back(); if (d->AllocateDescriptorSets(d->device, &a, &set)) set = 0; }
  if (!set) { VkDescriptorPoolSize n[] = {{VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, 2048}, {VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, 512}, {VK_DESCRIPTOR_TYPE_SAMPLER, 1024}, {VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT, 64}}; VkDescriptorPoolCreateInfo i{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO}; i.maxSets = 512; i.poolSizeCount = 4; i.pPoolSizes = n; VkDescriptorPool p; if (!d->good(d->CreateDescriptorPool(d->device, &i, nullptr, &p))) return 0; c->sets.push_back(p); a.descriptorPool = p; if (!d->good(d->AllocateDescriptorSets(d->device, &a, &set))) return 0; }
  std::vector<VkDescriptorImageInfo> what(s.places.size()); std::vector<VkWriteDescriptorSet> w; for (size_t i = 0; i < s.places.size(); i++) {
    Place &p = s.places[i]; VkDescriptorImageInfo &o = what[i]; o.imageLayout = VK_IMAGE_LAYOUT_GENERAL; if (p.what == 's' || p.what == 'f') { auto *x = p.what == 'f' ? fixed_sampler(p.fixed) : p.index < 16 ? of<Sampler>(given.samplers[p.index], Kind::Sampler) : nullptr; if (!x) x = plain_sampler(); if (!x) return 0; o.sampler = x->sampler; }
    else if (p.what == 'c') { o.imageView = c->targets[p.index & 7]; if (!o.imageView) return 0; }
    else if (p.what == 'b' && c->tiles && c->targets[p.index & 7]) o.imageView = c->targets[p.index & 7];
    else { auto *t = p.what == 'b' ? nullptr : p.index < 128 ? of<Texture>(given.textures[p.index], Kind::Texture) : nullptr; if (!t || (p.what == 'i' && !t->stored)) t = nothing(p.shape.c_str(), p.kind); if (!t) return 0; o.imageView = p.what != 't' ? t->stored : t->sampled; }
    VkWriteDescriptorSet x{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET}; x.dstSet = set; x.dstBinding = p.binding; x.descriptorCount = 1; x.descriptorType = descriptor(p); x.pImageInfo = &o; w.push_back(x);
  }
  d->UpdateDescriptorSets(d->device, uint32_t(w.size()), w.data(), 0, nullptr); return set;
}
/// With MXE_DEBUG: what a function gets when it is used for the first time.
static void tell(Stage &s, const MXEMetalStage &g, const MXEMetalState &m, const uint32_t *grid) {
  static const bool wanted = getenv("MXE_DEBUG") != nullptr; if (!wanted || s.told >> 31) return; s.told |= 1u << 31; std::string all;
  for (int i = 0; i < 31; i++) if (auto *b = of<Buffer>(g.buffers[i].object, Kind::Buffer)) all += " buffer " + std::to_string(i) + ": " + std::to_string(b->bytes) + " from " + std::to_string(g.buffers[i].offset) + (s.buffers >> i & 1 ? "," : " (unused),");
  for (Place &p : s.places) if (p.what == 't' || p.what == 'i') { auto *t = p.index < 128 ? of<Texture>(g.textures[p.index], Kind::Texture) : nullptr; all += std::string(p.what == 't' ? " texture " : " image ") + std::to_string(p.index) + " " + p.shape + ": " + (t ? std::to_string(t->made.width) + " x " + std::to_string(t->made.height) + " format " + std::to_string(t->made.format) + " type " + std::to_string(t->made.type) + " use " + std::to_string(t->made.usage) : std::string("none")) + ","; }
  for (uint32_t i : s.group) all += " group " + std::to_string(i) + ": " + std::to_string(m.group_memory[i]) + ","; if (grid) all += " grid " + std::to_string(grid[0]) + " x " + std::to_string(grid[1]) + " x " + std::to_string(grid[2]);
  fprintf(stderr, "MXE: Metal function %s gets%s\n", s.name.c_str(), all.c_str());
}
/// Binds what a stage receives. `words` counts the memory of a thread group.
static bool give(Commands *c, Pipeline *p, int n, const MXEMetalState &m, const uint32_t *grid, const uint32_t *group, uint32_t *words) {
  Device *d = device(); Stage &s = p->stages[n]; const MXEMetalStage &g = m.stages[n]; MXEMetalSlot at; if (!take(c, sizeof(MXEArguments), at)) return false; auto *a = reinterpret_cast<MXEArguments *>(contents(at)); memset(a, 0, sizeof *a); for (int i = 0; i < 31; i++) { a->buffers[i] = address(g.buffers[i]); note(c, g.buffers[i]); }
  for (int i = 0; i < 31; i++) if (!a->buffers[i] && (s.buffers & ~s.told) >> i & 1) { s.told |= 1u << i; auto *b = of<Buffer>(g.buffers[i].object, Kind::Buffer); fprintf(stderr, "MXE: the Metal function %s takes the buffer %d, but %s\n", s.name.c_str(), i, b ? "its offset is past the end" : "none is set"); }
  if (words) { uint64_t used = 0; for (uint32_t i : s.group) { a->group[i] = used; used += (uint64_t(m.group_memory[i]) + 15) & ~15ull; } if (s.block) { uint64_t w = m.block[0] ? m.block[0] : group[0], h = m.block[1] ? m.block[1] : group[1]; if (w > 1024 || h > 1024) return false; a->block = uint32_t(w | h << 16) | (c->tiles ? 1u << 31 : 0); a->group[31] = used; used += (w * h * s.block + 15) & ~15ull; } if (used > 1 << 20) return false; *words = uint32_t((s.group_memory + used) / 4); }
  tell(s, g, m, grid); if (s.constants) a->constants = s.constants->address; for (int i = 0; i < 128; i++) if (g.textures[i]) {
    a->textures[i / 64] |= 1ull << i % 64;
    if (auto *t = of<Texture>(g.textures[i], Kind::Texture); t && t->reverseStorage)
      a->reverseStorage[i / 64] |= 1ull << i % 64;
  }
  if (grid) memcpy(a->grid, grid, 12);
  VkDescriptorSet set = describe(c, s, g); if (!set) return false; auto point = p->kernel ? VK_PIPELINE_BIND_POINT_COMPUTE : VK_PIPELINE_BIND_POINT_GRAPHICS; d->CmdBindDescriptorSets(c->buffer, point, p->layout, uint32_t(n), 1, &set, 0, nullptr); uint64_t where = address(at); d->CmdPushConstants(c->buffer, p->layout, p->kernel ? VK_SHADER_STAGE_COMPUTE_BIT : n ? VK_SHADER_STAGE_FRAGMENT_BIT : VK_SHADER_STAGE_VERTEX_BIT, n ? 8 : 0, 8, &where); return true;
}

/// Textures beside a buffer that a stage uses, or only those that it writes to.
template <class T> static void used(const Stage &s, const MXEMetalStage &g, bool written, T use) { for (const Place &p : s.places) if ((p.what == 'i' || (p.what == 't' && !written)) && p.index < 128) if (Texture *t = beside(of<Texture>(g.textures[p.index], Kind::Texture))) use(t); }

// A Metal fence names the last update seen while encoding. Give each
// update its own Vulkan event so later updates cannot change an earlier
// wait. The Metal command buffer retains the opaque identity throughout.
static bool encoder_fence(Commands *c, uint64_t key, bool update) {
  Device *d = device();
  if (!key || c->drawing || d->lost) return false;
  constexpr VkPipelineStageFlags stages = VK_PIPELINE_STAGE_ALL_COMMANDS_BIT;
  if (update) {
    VkEventCreateInfo info{VK_STRUCTURE_TYPE_EVENT_CREATE_INFO};
    VkEvent mark = VK_NULL_HANDLE;
    if (!d->good(d->CreateEvent(d->device, &info, nullptr, &mark))) return false;
    c->marks.emplace_back(key, mark);
    d->CmdSetEvent(c->buffer, mark, stages);
    return true;
  }
  for (auto it = c->marks.rbegin(); it != c->marks.rend(); ++it) {
    if (it->first != key) continue;
    VkMemoryBarrier memory{VK_STRUCTURE_TYPE_MEMORY_BARRIER, nullptr, VK_ACCESS_MEMORY_WRITE_BIT,
                           VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT};
    d->CmdWaitEvents(c->buffer, 1, &it->second, stages, stages, 1, &memory, 0, nullptr, 0, nullptr);
    return true;
  }
  // An earlier segment or submission has no local event. Preserve the
  // existing queue-wide dependency and never wait for an unrecorded set.
  barrier(c->buffer);
  return true;
}

static bool dispatch(Commands *c, const MXEMetalState &m, const MXEMetalDispatch &k) {
  Device *d = device(); auto *p = of<Pipeline>(m.pipeline, Kind::Pipeline); if (!p || !p->kernel || c->drawing || !k.group[0] || !k.group[1] || !k.group[2] || uint64_t(k.group[0]) * k.group[1] * k.group[2] > 1024) return false; auto *in = of<Buffer>(k.indirect.object, Kind::Buffer); note(c, k.indirect);
  uint32_t grid[3], words = 0; for (int i = 0; i < 3; i++) { grid[i] = in ? ~0u : k.threads[i]; if (!grid[i]) return true; } used(p->stages[0], m.stages[0], false, [&](Texture *t) { fetch(c->buffer, c->beside, t); }); if (!give(c, p, 0, m, grid, k.group, &words)) return false; VkPipeline v = for_group(p, k.group, words); if (!v) return false; d->CmdBindPipeline(c->buffer, VK_PIPELINE_BIND_POINT_COMPUTE, v);
  if (in) d->CmdDispatchIndirect(c->buffer, in->buffer, k.indirect.offset); else d->CmdDispatch(c->buffer, (grid[0] - 1) / k.group[0] + 1, (grid[1] - 1) / k.group[1] + 1, (grid[2] - 1) / k.group[2] + 1); barrier(c->buffer);
  c->beside.right.clear(); /* it may have written to any buffer */ used(p->stages[0], m.stages[0], true, [&](Texture *t) { store(c->buffer, c->beside, t); }); return true;
}

/// Between a texture in the memory of the program and the one that is drawn into instead of it.
static void carry(Commands *c, uint64_t texture, bool back) {
  auto *t = of<Texture>(texture, Kind::Texture); if (!t || !t->drawn) return; const VkImageSubresourceLayers whole{VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}; VkImageCopy r{whole, {}, whole, {}, {t->made.width, t->made.height, 1}};
  device()->CmdCopyImage(c->buffer, (back ? t->drawn : t)->image, VK_IMAGE_LAYOUT_GENERAL, (back ? t : t->drawn)->image, VK_IMAGE_LAYOUT_GENERAL, 1, &r); barrier(c->buffer);
}
static bool pass(Commands *c, const MXEMetalPass &m) {
  Device *d = device(); if (c->drawing) return false; VkRenderingAttachmentInfo color[8], depth, stencil; uint32_t n = 0, w = m.width, h = m.height; auto fill = [&](const MXEMetalAttachment &a, VkRenderingAttachmentInfo &o) {
    o = {VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO}; auto *t = of<Texture>(a.texture, Kind::Texture); if (!t) return true; if (a.load != 2 || m.width || m.height) fetch(c->buffer, c->beside, t); if (t->drawn) { if (a.load == 1) carry(c, a.texture, false); t = t->drawn; } VkImageView v = target(t, a.mipmap, a.layer, m.layers); if (!v) return false; o.imageView = v; o.imageLayout = VK_IMAGE_LAYOUT_GENERAL;
    o.loadOp = a.load == 2 ? VK_ATTACHMENT_LOAD_OP_CLEAR : a.load == 1 ? VK_ATTACHMENT_LOAD_OP_LOAD : VK_ATTACHMENT_LOAD_OP_DONT_CARE; o.storeOp = VK_ATTACHMENT_STORE_OP_STORE;  // the pass may be interrupted
    uint32_t tw = std::max(1u, t->made.width >> a.mipmap), th = std::max(1u, t->made.height >> a.mipmap); w = w ? std::min(w, tw) : tw; h = h ? std::min(h, th) : th;
    if (auto *r = of<Texture>(a.resolve, Kind::Texture); r && (a.store == 2 || a.store == 3)) { if (r->drawn) r = r->drawn; o.resolveImageView = target(r, a.resolve_mipmap, a.resolve_layer, m.layers); if (!o.resolveImageView) return false; o.resolveImageLayout = VK_IMAGE_LAYOUT_GENERAL; o.resolveMode = t->format.aspect == VK_IMAGE_ASPECT_COLOR_BIT && !whole_numbers(t->format.format) ? VK_RESOLVE_MODE_AVERAGE_BIT : VK_RESOLVE_MODE_SAMPLE_ZERO_BIT; } return true; };
  for (uint32_t i = 0; i < 8; i++) { if (!fill(m.targets[i], color[i])) return false; c->targets[i] = color[i].imageView; auto *t = of<Texture>(m.targets[i].texture, Kind::Texture); if (!t) continue; n = i + 1; const double *k = m.targets[i].clear; int whole = whole_numbers(t->format.format); for (int j = 0; j < 4; j++) if (whole == 2) color[i].clearValue.color.int32[j] = int32_t(k[j]); else if (whole) color[i].clearValue.color.uint32[j] = uint32_t(k[j]); else color[i].clearValue.color.float32[j] = float(k[j]); }
  if (!fill(m.depth, depth) || !fill(m.stencil, stencil)) return false; depth.clearValue.depthStencil.depth = float(m.depth.clear[0]); stencil.clearValue.depthStencil.stencil = uint32_t(m.stencil.clear[0]); if (!w || !h) return false;
  VkRenderingInfo r{VK_STRUCTURE_TYPE_RENDERING_INFO}; r.renderArea.extent = {w, h}; r.layerCount = m.layers ? m.layers : 1; r.colorAttachmentCount = n; r.pColorAttachments = color; if (depth.imageView) r.pDepthAttachment = &depth; if (stencil.imageView) r.pStencilAttachment = &stencil; d->CmdBeginRendering(c->buffer, &r); c->drawing = true; c->width = w; c->height = h; c->pass = m; return true;
}
static void pass_end(Commands *c);
/// Kernels cannot run inside of a pass. It ends, the kernel changes its targets as images, and the pass goes on with them.
static bool tiles(Commands *c, const MXEMetalState &m, const uint32_t *threads) {
  if (!c->drawing || !m.block[0] || !m.block[1] || !threads[0] || !threads[1]) return false;
  MXEMetalPass p = c->pass; for (auto &a : p.targets) if (auto *t = of<Texture>(a.texture, Kind::Texture); t && (t->made.samples > 1 || !storable(t->format, t->tiling))) { fprintf(stderr, "MXE: a Metal function for tiles cannot change a target of format %u with %u samples\n", t->made.format, t->made.samples); return false; }
  uint32_t across = (c->width - 1) / m.block[0] + 1, down = (c->height - 1) / m.block[1] + 1; MXEMetalDispatch k{{across * threads[0], down * threads[1], 1}, {threads[0], threads[1], 1}, {}};
  pass_end(c); c->tiles = true; bool ok = dispatch(c, m, k); c->tiles = false; for (auto &a : p.targets) store(c->buffer, c->beside, of<Texture>(a.texture, Kind::Texture)); for (auto &a : p.targets) a.load = 1; p.depth.load = p.stencil.load = 1; return pass(c, p) && ok;
}
static void pass_end(Commands *c) { if (!c->drawing) return; device()->CmdEndRendering(c->buffer); c->drawing = false; barrier(c->buffer); for (Texture *t : c->beside.changed) store(c->buffer, c->beside, t); c->beside.changed.clear(); for (auto &a : c->pass.targets) { store(c->buffer, c->beside, of<Texture>(a.texture, Kind::Texture)); if (a.store == 2 || a.store == 3) store(c->buffer, c->beside, of<Texture>(a.resolve, Kind::Texture)); carry(c, a.texture, true); if (a.store == 2 || a.store == 3) carry(c, a.resolve, true); } }

static bool draw(Commands *c, const MXEMetalState &m, const MXEMetalDraw &k) {
  Device *d = device(); auto *p = of<Pipeline>(m.pipeline, Kind::Pipeline); if (!p || p->kernel || !c->drawing) return false; static const VkPrimitiveTopology kinds[] = {VK_PRIMITIVE_TOPOLOGY_POINT_LIST, VK_PRIMITIVE_TOPOLOGY_LINE_LIST, VK_PRIMITIVE_TOPOLOGY_LINE_STRIP, VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST, VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP}; if (k.primitive > 4) return false; VkCommandBuffer b = c->buffer;
  // Contents cannot be fetched within a pass, so it is interrupted.
  bool late = false; for (int n = 0; n < 2; n++) used(p->stages[n], m.stages[n], false, [&](Texture *t) { late |= !c->beside.right.count(t); });
  if (late) { MXEMetalPass w = c->pass; pass_end(c); for (int n = 0; n < 2; n++) used(p->stages[n], m.stages[n], false, [&](Texture *t) { fetch(c->buffer, c->beside, t); }); for (auto &a : w.targets) a.load = 1; w.depth.load = w.stencil.load = 1; if (!pass(c, w)) return false; }
  for (int n = 0; n < 2; n++) used(p->stages[n], m.stages[n], true, [&](Texture *t) { c->beside.changed.insert(t); });
  VkPipeline v = for_primitive(p, kinds[k.primitive], m.lines != 0, m.clamps != 0); if (!v || !give(c, p, 0, m, nullptr, nullptr, nullptr) || !give(c, p, 1, m, nullptr, nullptr, nullptr)) return false; d->CmdBindPipeline(b, VK_PIPELINE_BIND_POINT_GRAPHICS, v);
  if (p->fetches && !d->ordered) { VkMemoryBarrier w{VK_STRUCTURE_TYPE_MEMORY_BARRIER, nullptr, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, VK_ACCESS_INPUT_ATTACHMENT_READ_BIT}; d->CmdPipelineBarrier(b, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, VK_DEPENDENCY_BY_REGION_BIT, 1, &w, 0, nullptr, 0, nullptr); }
  for (uint32_t i = 0; i < 31; i++) if (p->vertex_buffers >> i & 1) { auto *x = of<Buffer>(m.stages[0].buffers[i].object, Kind::Buffer); if (!x) return false; VkDeviceSize at = m.stages[0].buffers[i].offset; d->CmdBindVertexBuffers(b, i, 1, &x->buffer, &at); }
  // Metal counts upwards, Vulkan downwards: a viewport of negative height turns the picture.
  const double *q = m.viewport; bool any = q[2] > 0 && q[3] > 0; double w = any ? q[2] : c->width, h = any ? q[3] : c->height; VkViewport view{float(any ? q[0] : 0), float((any ? q[1] : 0) + h), float(w), float(-h), float(any ? q[4] : 0), float(any ? q[5] : 1)}; d->CmdSetViewport(b, 0, 1, &view);
  uint32_t x = std::min(m.scissor[0], c->width), y = std::min(m.scissor[1], c->height); bool cut = m.scissor[2] || m.scissor[3]; VkRect2D area{{int32_t(cut ? x : 0), int32_t(cut ? y : 0)}, {cut ? std::min(m.scissor[2], c->width - x) : c->width, cut ? std::min(m.scissor[3], c->height - y) : c->height}}; d->CmdSetScissor(b, 0, 1, &area);
  d->CmdSetCullMode(b, VkCullModeFlags(m.cull & 3)); d->CmdSetFrontFace(b, m.winding ? VK_FRONT_FACE_COUNTER_CLOCKWISE : VK_FRONT_FACE_CLOCKWISE); d->CmdSetPrimitiveTopology(b, kinds[k.primitive]); d->CmdSetPrimitiveRestartEnable(b, k.primitive == 2 || k.primitive == 4); /* the highest index ends a strip */ bool depth = p->made.depth && (m.depth_compare != 7 || m.depth_write); d->CmdSetDepthTestEnable(b, depth); d->CmdSetDepthWriteEnable(b, depth && m.depth_write); d->CmdSetDepthCompareOp(b, VkCompareOp(m.depth_compare & 7));
  bool bias = m.bias != 0 || m.slope != 0; d->CmdSetDepthBiasEnable(b, bias); d->CmdSetDepthBias(b, m.bias, m.bias_clamp, m.slope); d->CmdSetBlendConstants(b, m.blend); d->CmdSetStencilTestEnable(b, p->made.stencil && m.stencil_on);
  static const VkStencilOp ops[] = {VK_STENCIL_OP_KEEP, VK_STENCIL_OP_ZERO, VK_STENCIL_OP_REPLACE, VK_STENCIL_OP_INCREMENT_AND_CLAMP, VK_STENCIL_OP_DECREMENT_AND_CLAMP, VK_STENCIL_OP_INVERT, VK_STENCIL_OP_INCREMENT_AND_WRAP, VK_STENCIL_OP_DECREMENT_AND_WRAP}; auto side = [&](VkStencilFaceFlags f, const MXEMetalStencil &s) { d->CmdSetStencilOp(b, f, ops[s.fail & 7], ops[s.pass & 7], ops[s.depth_fail & 7], VkCompareOp(s.compare & 7)); d->CmdSetStencilCompareMask(b, f, s.read); d->CmdSetStencilWriteMask(b, f, s.write); d->CmdSetStencilReference(b, f, s.reference); }; side(VK_STENCIL_FACE_FRONT_BIT, m.front); side(VK_STENCIL_FACE_BACK_BIT, m.back);
  auto *in = of<Buffer>(k.indirect.object, Kind::Buffer); note(c, k.indirect); note(c, k.indices); if (k.indexed) { auto *i = of<Buffer>(k.indices.object, Kind::Buffer); if (!i || k.indices.offset >= i->bytes) return false; d->CmdBindIndexBuffer(b, i->buffer, k.indices.offset, k.index_type ? VK_INDEX_TYPE_UINT32 : VK_INDEX_TYPE_UINT16); if (in) d->CmdDrawIndexedIndirect(b, in->buffer, k.indirect.offset, 1, 0); else if (k.indices.offset + uint64_t(k.count) * (k.index_type ? 4 : 2) <= i->bytes) d->CmdDrawIndexed(b, k.count, k.instances, 0, k.base_vertex, k.base_instance); else return false; }
  else if (in) d->CmdDrawIndirect(b, in->buffer, k.indirect.offset, 1, 0); else d->CmdDraw(b, k.count, k.instances, k.first, k.base_instance); return true;
}

static bool copy(Commands *c, const MXEMetalCopy &m) {
  Device *d = device(); if (c->drawing) return false; auto *f = of<Buffer>(m.from.object, Kind::Buffer), *t = of<Buffer>(m.to.object, Kind::Buffer); note(c, m.from); note(c, m.to); auto *ft = of<Texture>(m.from_texture, Kind::Texture), *tt = of<Texture>(m.to_texture, Kind::Texture); VkCommandBuffer b = c->buffer; auto within = [](Buffer *x, uint64_t at, uint64_t n) { return x && at <= x->bytes && n <= x->bytes - at; };
  auto layers = [](Texture *x, uint32_t mip, uint32_t layer, bool one) { VkImageAspectFlags a = x->format.aspect; if (one && a & VK_IMAGE_ASPECT_DEPTH_BIT) a = VK_IMAGE_ASPECT_DEPTH_BIT; return VkImageSubresourceLayers{a, x->made.first_mipmap + mip, x->made.first_layer + layer, 1}; };
  auto inside = [&](Texture *x, const uint32_t *at, uint32_t mip, uint32_t layer) { if (!x || mip >= x->made.mipmaps || layer >= x->made.layers * (x->made.type == 5 || x->made.type == 6 ? 6 : 1)) return false; const uint32_t whole[] = {x->made.width, x->made.height, x->made.depth}; for (int i = 0; i < 3; i++) if (uint64_t(at[i]) + m.size[i] > std::max(1u, whole[i] >> mip) || !m.size[i]) return false; return true; };
  auto moves = [&](Texture *x, Buffer *y, uint64_t at, const uint32_t *place, uint32_t mip, uint32_t layer, bool in) {
    if (!inside(x, place, mip, layer)) return false; const Format &p = x->format; uint64_t across = (m.size[0] + p.side - 1) / p.side * p.block, down = (m.size[1] + p.side - 1) / p.side, row = m.row ? m.row : across, image = m.image ? m.image : row * down; if (row < across || row % p.block || image % row || !within(y, at, image * (m.size[2] - 1) + row * (down - 1) + across)) return false;
    VkBufferImageCopy r{at, uint32_t(row / p.block * p.side), uint32_t(image / row * p.side), layers(x, mip, layer, true), {int32_t(place[0]), int32_t(place[1]), int32_t(place[2])}, {m.size[0], m.size[1], m.size[2]}}; if (in) d->CmdCopyBufferToImage(b, y->buffer, x->image, VK_IMAGE_LAYOUT_GENERAL, 1, &r); else d->CmdCopyImageToBuffer(b, x->image, VK_IMAGE_LAYOUT_GENERAL, y->buffer, 1, &r); return true; };
  fetch(b, c->beside, ft); fetch(b, c->beside, tt);
  switch (m.what) {
    case MXE_COPY_BUFFER: { if (!m.bytes) return true; if (!within(f, m.from.offset, m.bytes) || !within(t, m.to.offset, m.bytes)) return false; VkBufferCopy r{m.from.offset, m.to.offset, m.bytes}; d->CmdCopyBuffer(b, f->buffer, t->buffer, 1, &r); break; }
    case MXE_COPY_FILL: if (!within(t, m.to.offset, m.bytes) || m.to.offset % 4 || m.bytes % 4) return false; if (m.bytes) d->CmdFillBuffer(b, t->buffer, m.to.offset, m.bytes, (m.value & 255) * 0x01010101u); break;
    case MXE_COPY_IN: if (!moves(tt, f, m.from.offset, m.to_at, m.to_mipmap, m.to_layer, true)) return false; break;
    case MXE_COPY_OUT: if (!moves(ft, t, m.to.offset, m.from_at, m.from_mipmap, m.from_layer, false)) return false; break;
    case MXE_COPY_TEXTURE: { if (!inside(ft, m.from_at, m.from_mipmap, m.from_layer) || !inside(tt, m.to_at, m.to_mipmap, m.to_layer) || ft->format.block != tt->format.block) return false; VkImageCopy r{layers(ft, m.from_mipmap, m.from_layer, false), {int32_t(m.from_at[0]), int32_t(m.from_at[1]), int32_t(m.from_at[2])}, layers(tt, m.to_mipmap, m.to_layer, false), {int32_t(m.to_at[0]), int32_t(m.to_at[1]), int32_t(m.to_at[2])}, {m.size[0], m.size[1], m.size[2]}}; d->CmdCopyImage(b, ft->image, VK_IMAGE_LAYOUT_GENERAL, tt->image, VK_IMAGE_LAYOUT_GENERAL, 1, &r); break; }
    case MXE_COPY_MIPMAPS: {
      if (!tt) return false; uint32_t n = tt->made.layers * (tt->made.type == 5 || tt->made.type == 6 ? 6 : 1); int32_t s[3] = {int32_t(tt->made.width), int32_t(tt->made.height), int32_t(tt->made.depth)}; for (uint32_t i = 1; i < tt->made.mipmaps; i++) { int32_t h[3]; for (int j = 0; j < 3; j++) h[j] = std::max(1, s[j] / 2); VkImageSubresourceLayers a = layers(tt, i - 1, 0, false), z = layers(tt, i, 0, false); a.layerCount = z.layerCount = n; VkImageBlit r{a, {{0, 0, 0}, {s[0], s[1], s[2]}}, z, {{0, 0, 0}, {h[0], h[1], h[2]}}}; d->CmdBlitImage(b, tt->image, VK_IMAGE_LAYOUT_GENERAL, tt->image, VK_IMAGE_LAYOUT_GENERAL, 1, &r, VK_FILTER_LINEAR); barrier(b); memcpy(s, h, sizeof s); } break; }
    default: return false;
  }
  barrier(b); if (t) c->beside.right.clear(); store(b, c->beside, tt); return true;
}

/// Clears the buffers that these commands are the first to use. NULL if there are none.
static VkCommandBuffer clearing(Commands *c) {
  Device *d = device(); VkCommandBuffer b = nullptr;
  for (Buffer *x : c->fresh) {
    if (!x->fresh.exchange(false)) continue;
    if (!b) {
      VkCommandBufferAllocateInfo a{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, nullptr, c->pool, VK_COMMAND_BUFFER_LEVEL_PRIMARY, 1}; VkCommandBufferBeginInfo i{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}; i.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
      if (!d->good(d->AllocateCommandBuffers(d->device, &a, &b)) || !d->good(d->BeginCommandBuffer(b, &i))) return nullptr;
      barrier(b);
    }
    clear(b, x);
  }
  if (b) { barrier(b); if (!d->good(d->EndCommandBuffer(b))) return nullptr; }
  return b;
}
/// False without `copies` if the commands need some.
static bool send(Commands *c, bool copies, bool *need = nullptr) { Device *d = device(); std::lock_guard<std::mutex> one(d->submitting); if (!copies) for (Buffer *b : c->beside.outside) if (b->copy) { *need = true; return false; } if (c->sent || d->lost || !d->good(d->EndCommandBuffer(c->buffer))) return false; VkSubmitInfo s{VK_STRUCTURE_TYPE_SUBMIT_INFO}; VkCommandBuffer all[] = {clearing(c), c->buffer}; s.commandBufferCount = all[0] ? 2 : 1; s.pCommandBuffers = all[0] ? all : all + 1; return c->sent = d->good(d->QueueSubmit(d->queue, 1, &s, c->fence)); }
static bool commit(Commands *c) {
  if (c->sent) return false; pass_end(c); bool need = false; if (send(c, false, &need) || !need) return c->sent;
  static std::mutex copying; std::lock_guard<std::mutex> one(copying); /* the next commands see what these have done */ Device *d = device(); bring(c->beside.outside); if (!send(c, true)) return false; if (d->good(d->WaitForFences(d->device, 1, &c->fence, VK_TRUE, UINT64_MAX))) collect(c->beside.outside); return true;
}
static uint64_t wait(Commands *c, uint64_t time) { Device *d = device(); if (!c->sent || d->lost) return 2; VkResult r = d->WaitForFences(d->device, 1, &c->fence, VK_TRUE, time); return r == VK_SUCCESS ? c->broken ? 2 : 1 : r == VK_TIMEOUT ? 0 : (d->good(r), 2); }
}  // namespace metal

using namespace metal;
uint64_t metal_commands(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t e) {
  switch (call) {
    case MXE_METAL_PIPELINE: { std::string error; auto *p = pipeline(*reinterpret_cast<const MXEMetalPipeline *>(a), error); if (!p && c) { strncpy(reinterpret_cast<char *>(b), error.c_str(), c - 1); reinterpret_cast<char *>(b)[c - 1] = 0; } return uint64_t(p); }
    case MXE_METAL_COMMANDS: return uint64_t(commands());
    case MXE_METAL_FREE: if (auto *p = of<Pipeline>(a, Kind::Pipeline)) release(p); else if (auto *x = of<Commands>(a, Kind::Commands)) release(x); return 1;
  }
  // The new call leaves a zero so older hosts ignore it without marking
  // the command buffer broken. Their existing implicit barriers still apply.
  auto *x = of<Commands>(call == MXE_METAL_FENCE ? b : a, Kind::Commands); if (!x) return 0; if (call == MXE_METAL_WAIT) return wait(x, b); if (x->sent) return 0; bool ok = false;
  switch (call) {
    case MXE_METAL_BYTES: { auto &s = *reinterpret_cast<MXEMetalSlot *>(e); ok = c && c <= 1 << 28 && take(x, c, s); if (ok && b) memcpy(contents(s), reinterpret_cast<const void *>(b), c); break; }
    case MXE_METAL_PASS: ok = pass(x, *reinterpret_cast<const MXEMetalPass *>(b)); break;
    case MXE_METAL_DRAW: ok = draw(x, *reinterpret_cast<const MXEMetalState *>(b), *reinterpret_cast<const MXEMetalDraw *>(c)); break;
    case MXE_METAL_PASS_END: pass_end(x); ok = true; break;
    case MXE_METAL_DISPATCH: ok = dispatch(x, *reinterpret_cast<const MXEMetalState *>(b), *reinterpret_cast<const MXEMetalDispatch *>(c)); break;
    case MXE_METAL_TILES: ok = tiles(x, *reinterpret_cast<const MXEMetalState *>(b), reinterpret_cast<const uint32_t *>(c)); break;
    case MXE_METAL_COPY: ok = copy(x, *reinterpret_cast<const MXEMetalCopy *>(b)); break;
    case MXE_METAL_FENCE: ok = encoder_fence(x, c, e != 0); break;
    case MXE_METAL_COMMIT: ok = commit(x); break;
  }
  if (!ok) x->broken = true; return ok;  // the program learns of it when the commands are done
}
