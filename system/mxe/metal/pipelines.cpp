#include "pipelines.h"
#include "air.h"
#include <new>
#include <sstream>
#include <string.h>

namespace metal {
static bool stage(const MXEMetalFunction &f, const char *varyings, bool several, Stage &s, std::string &layout, std::string &error) {
  Device *d = device(); MXEShader x; mxe_air_translate(f.code, f.bytes, f.name ? f.name : "", varyings, several, &x); if (x.error) { error = std::string(f.name ? f.name : "function") + ": " + x.error; mxe_air_free(&x); return false; }
  VkShaderModuleCreateInfo m{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO}; m.codeSize = x.count * 4; m.pCode = x.words; bool ok = d->good(d->CreateShaderModule(d->device, &m, nullptr, &s.module)); layout = x.layout; s.name = f.name ? f.name : ""; s.group_memory = x.group_memory;
  if (ok && x.constant_bytes) { s.constants = buffer(x.constant_bytes); ok = s.constants; if (ok) memcpy(s.constants->contents, x.constants, x.constant_bytes); } mxe_air_free(&x); if (!ok) { error = "the graphics driver does not take the function"; return false; }
  std::istringstream lines(layout); std::string line; while (std::getline(lines, line)) {
    std::istringstream w(line); std::string what, shape, kind, how; uint64_t n = 0, value = 0; w >> what >> n; Place p{}; p.index = uint32_t(n);
    if (what == "texture") { w >> shape >> kind >> how; p.what = how == "sample" ? 't' : 'i'; p.binding = p.index + (p.what == 't' ? MXE_TEXTURES : MXE_IMAGES); p.shape = shape; p.kind = kind[0]; }
    else if (what == "tile") { w >> shape >> kind; p.what = 'b'; p.binding = p.index + MXE_TILES; p.shape = shape; p.kind = kind[0]; }
    else if (what == "sampler") { p.what = 's'; p.binding = p.index + MXE_SAMPLERS; } else if (what == "fixed") { w >> value; p.what = 'f'; p.binding = p.index + MXE_FIXED_SAMPLERS; p.fixed = value; } else if (what == "fetch") { p.what = 'c'; p.binding = p.index + MXE_TARGETS; } else { if (what == "block") s.block = p.index; if (what == "group") s.group.push_back(p.index); if (what == "buffer" && p.index < 31) s.buffers |= 1u << p.index; continue; } s.places.push_back(p);
  }
  return true;
}
VkDescriptorType descriptor(const Place &p) { return p.what == 't' ? VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE : p.what == 'i' || p.what == 'b' ? VK_DESCRIPTOR_TYPE_STORAGE_IMAGE : p.what == 'c' ? VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT : VK_DESCRIPTOR_TYPE_SAMPLER; }
static bool set(Stage &s, VkShaderStageFlags who) {
  Device *d = device(); std::vector<VkDescriptorSetLayoutBinding> b; for (Place &p : s.places) b.push_back({p.binding, descriptor(p), 1, who, nullptr});
  VkDescriptorSetLayoutCreateInfo i{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO}; i.bindingCount = uint32_t(b.size()); i.pBindings = b.data(); return d->good(d->CreateDescriptorSetLayout(d->device, &i, nullptr, &s.set));
}

Pipeline *pipeline(const MXEMetalPipeline &m, std::string &error) {
  Device *d = device(); if (!d || d->lost) { error = "the graphics device is gone"; return nullptr; } auto *p = new (std::nothrow) Pipeline; if (!p) return nullptr; p->kernel = !m.draws; p->made = m; std::string first, second; bool ok = stage(m.first, "", false, p->stages[0], first, error) && (p->kernel || !m.fragment.code || stage(m.fragment, first.c_str(), m.samples > 1, p->stages[1], second, error));
  for (Place &x : p->stages[1].places) p->fetches |= x.what == 'c'; if (ok && p->fetches && (!d->fetch || (m.samples > 1 && !d->each_sample))) { error = d->fetch ? "the graphics driver cannot read each sample of a target while drawing" : "the graphics driver cannot read a target while drawing"; ok = false; }
  ok = ok && set(p->stages[0], p->kernel ? VK_SHADER_STAGE_COMPUTE_BIT : VK_SHADER_STAGE_VERTEX_BIT) && set(p->stages[1], VK_SHADER_STAGE_FRAGMENT_BIT);
  if (ok) { VkDescriptorSetLayout sets[] = {p->stages[0].set, p->stages[1].set}; VkPushConstantRange r[] = {{VkShaderStageFlags(p->kernel ? VK_SHADER_STAGE_COMPUTE_BIT : VK_SHADER_STAGE_VERTEX_BIT), 0, 8}, {VK_SHADER_STAGE_FRAGMENT_BIT, 8, 8}}; VkPipelineLayoutCreateInfo l{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO}; l.setLayoutCount = 2; l.pSetLayouts = sets; l.pushConstantRangeCount = p->kernel ? 1 : 2; l.pPushConstantRanges = r; ok = d->good(d->CreatePipelineLayout(d->device, &l, nullptr, &p->layout)); }
  for (auto &a : p->made.attributes) if (a.format && a.buffer < 31) p->vertex_buffers |= 1u << a.buffer;
  // Compiled now as far as possible, because programs expect the time and the errors here.
  const uint32_t one[3] = {1, 1, 1}; if (ok && !(p->kernel ? for_group(p, one, p->stages[0].group_memory / 4) : for_primitive(p, VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST, false, false))) ok = false;
  if (!ok) { if (error.empty()) error = "the graphics driver does not take the pipeline"; release(p); return nullptr; } p->made.first.code = p->made.fragment.code = nullptr; p->made.first.name = nullptr; return p;
}
void release(Pipeline *p) {
  Device *d = device(); for (auto &x : p->all) d->DestroyPipeline(d->device, x.second, nullptr); if (p->layout) d->DestroyPipelineLayout(d->device, p->layout, nullptr);
  for (Stage &s : p->stages) { if (s.module) d->DestroyShaderModule(d->device, s.module, nullptr); if (s.set) d->DestroyDescriptorSetLayout(d->device, s.set, nullptr); if (s.constants) release(s.constants); } delete p;
}

VkPipeline for_group(Pipeline *p, const uint32_t t[3], uint32_t words) {
  Device *d = device(); std::lock_guard<std::mutex> one(p->lock); VkPipeline &x = p->all[{t[0], t[1], t[2], words}]; if (x) return x; uint32_t v[4] = {t[0], t[1], t[2], words ? words : 1}; VkSpecializationMapEntry e[4] = {{0, 0, 4}, {1, 4, 4}, {2, 8, 4}, {3, 12, 4}}; VkSpecializationInfo s{4, e, 16, v};
  VkComputePipelineCreateInfo c{VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO}; c.stage = {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0, VK_SHADER_STAGE_COMPUTE_BIT, p->stages[0].module, "main", &s}; c.layout = p->layout; return d->good(d->CreateComputePipelines(d->device, 0, 1, &c, nullptr, &x)) ? x : x = 0;
}

static VkFormat attribute(uint32_t m) {
  // MTLVertexFormat in blocks of 2, 3 and 4 parts, then single ones.
#define V3(t) VK_FORMAT_R8G8_##t, VK_FORMAT_R8G8B8_##t, VK_FORMAT_R8G8B8A8_##t
#define W3(t) VK_FORMAT_R16G16_##t, VK_FORMAT_R16G16B16_##t, VK_FORMAT_R16G16B16A16_##t
#define L4(t) VK_FORMAT_R32_##t, VK_FORMAT_R32G32_##t, VK_FORMAT_R32G32B32_##t, VK_FORMAT_R32G32B32A32_##t
  static const VkFormat all[] = {VK_FORMAT_UNDEFINED, V3(UINT), V3(SINT), V3(UNORM), V3(SNORM), W3(UINT), W3(SINT), W3(UNORM), W3(SNORM), W3(SFLOAT), L4(SFLOAT), L4(SINT), L4(UINT), VK_FORMAT_A2B10G10R10_SNORM_PACK32, VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_FORMAT_B8G8R8A8_UNORM, VK_FORMAT_UNDEFINED, VK_FORMAT_UNDEFINED,
    VK_FORMAT_R8_UINT, VK_FORMAT_R8_SINT, VK_FORMAT_R8_UNORM, VK_FORMAT_R8_SNORM, VK_FORMAT_R16_UINT, VK_FORMAT_R16_SINT, VK_FORMAT_R16_UNORM, VK_FORMAT_R16_SNORM, VK_FORMAT_R16_SFLOAT, VK_FORMAT_B10G11R11_UFLOAT_PACK32, VK_FORMAT_E5B9G9R9_UFLOAT_PACK32};
  return m < sizeof all / sizeof *all ? all[m] : VK_FORMAT_UNDEFINED;
}
static VkBlendFactor factor(uint32_t m) {
  static const VkBlendFactor all[] = {VK_BLEND_FACTOR_ZERO, VK_BLEND_FACTOR_ONE, VK_BLEND_FACTOR_SRC_COLOR, VK_BLEND_FACTOR_ONE_MINUS_SRC_COLOR, VK_BLEND_FACTOR_SRC_ALPHA, VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA, VK_BLEND_FACTOR_DST_COLOR, VK_BLEND_FACTOR_ONE_MINUS_DST_COLOR, VK_BLEND_FACTOR_DST_ALPHA, VK_BLEND_FACTOR_ONE_MINUS_DST_ALPHA, VK_BLEND_FACTOR_SRC_ALPHA_SATURATE,
    VK_BLEND_FACTOR_CONSTANT_COLOR, VK_BLEND_FACTOR_ONE_MINUS_CONSTANT_COLOR, VK_BLEND_FACTOR_CONSTANT_ALPHA, VK_BLEND_FACTOR_ONE_MINUS_CONSTANT_ALPHA, VK_BLEND_FACTOR_SRC1_COLOR, VK_BLEND_FACTOR_ONE_MINUS_SRC1_COLOR, VK_BLEND_FACTOR_SRC1_ALPHA, VK_BLEND_FACTOR_ONE_MINUS_SRC1_ALPHA};
  return m < sizeof all / sizeof *all ? all[m] : VK_BLEND_FACTOR_ZERO;
}

VkPipeline for_primitive(Pipeline *p, VkPrimitiveTopology t, bool lines, bool clamps) {
  // Within points, lines and triangles the kind of primitive is chosen while drawing.
  uint32_t family = t == VK_PRIMITIVE_TOPOLOGY_POINT_LIST ? 0 : t <= VK_PRIMITIVE_TOPOLOGY_LINE_STRIP ? 1 : 2; Device *d = device(); std::lock_guard<std::mutex> one(p->lock); VkPipeline &x = p->all[{family, lines, clamps}]; if (x) return x; const MXEMetalPipeline &m = p->made;
  VkPipelineShaderStageCreateInfo s[2] = {{VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0, VK_SHADER_STAGE_VERTEX_BIT, p->stages[0].module, "main", nullptr}, {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0, VK_SHADER_STAGE_FRAGMENT_BIT, p->stages[1].module, "main", nullptr}};
  std::vector<VkVertexInputAttributeDescription> a; std::vector<VkVertexInputBindingDescription> b; for (uint32_t i = 0; i < 31; i++) { auto &v = m.attributes[i]; if (v.format && v.buffer < 31) a.push_back({i, v.buffer, attribute(v.format), v.offset}); if (p->vertex_buffers >> i & 1) b.push_back({i, m.layouts[i].step ? m.layouts[i].stride : 0, m.layouts[i].step == 2 ? VK_VERTEX_INPUT_RATE_INSTANCE : VK_VERTEX_INPUT_RATE_VERTEX}); }
  VkPipelineVertexInputStateCreateInfo in{VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO}; in.vertexAttributeDescriptionCount = uint32_t(a.size()); in.pVertexAttributeDescriptions = a.data(); in.vertexBindingDescriptionCount = uint32_t(b.size()); in.pVertexBindingDescriptions = b.data();
  VkPipelineInputAssemblyStateCreateInfo as{VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO}; as.topology = family == 0 ? VK_PRIMITIVE_TOPOLOGY_POINT_LIST : family == 1 ? VK_PRIMITIVE_TOPOLOGY_LINE_LIST : VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST; VkPipelineViewportStateCreateInfo vp{VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO}; vp.viewportCount = vp.scissorCount = 1;
  VkPipelineRasterizationStateCreateInfo r{VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO}; r.polygonMode = lines ? VK_POLYGON_MODE_LINE : VK_POLYGON_MODE_FILL; r.depthClampEnable = clamps; r.lineWidth = 1; VkPipelineMultisampleStateCreateInfo ms{VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO}; ms.rasterizationSamples = VkSampleCountFlagBits(m.samples ? m.samples : 1); ms.alphaToCoverageEnable = m.alpha_to_coverage != 0;
  VkPipelineDepthStencilStateCreateInfo ds{VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO}; ds.maxDepthBounds = 1; VkPipelineColorBlendAttachmentState c[8]{}; VkFormat f[8]{}; uint32_t n = 0; static const VkBlendOp ops[] = {VK_BLEND_OP_ADD, VK_BLEND_OP_SUBTRACT, VK_BLEND_OP_REVERSE_SUBTRACT, VK_BLEND_OP_MIN, VK_BLEND_OP_MAX};
  for (uint32_t i = 0; i < 8; i++) { auto &g = m.targets[i]; if (!g.format) continue; n = i + 1; f[i] = format(g.format).format; uint32_t w = (g.mask & 8 ? 1 : 0) | (g.mask & 4 ? 2 : 0) | (g.mask & 2 ? 4 : 0) | (g.mask & 1 ? 8 : 0); c[i] = {g.blends != 0, factor(g.source), factor(g.target), ops[g.operation % 5], factor(g.source_alpha), factor(g.target_alpha), ops[g.operation_alpha % 5], w}; }
  VkPipelineColorBlendStateCreateInfo cb{VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO}; cb.attachmentCount = n; if (p->fetches && d->ordered) cb.flags = VK_PIPELINE_COLOR_BLEND_STATE_CREATE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_BIT_EXT; cb.pAttachments = c; static const VkDynamicState dynamic[] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR, VK_DYNAMIC_STATE_DEPTH_BIAS, VK_DYNAMIC_STATE_BLEND_CONSTANTS, VK_DYNAMIC_STATE_STENCIL_COMPARE_MASK, VK_DYNAMIC_STATE_STENCIL_WRITE_MASK, VK_DYNAMIC_STATE_STENCIL_REFERENCE, VK_DYNAMIC_STATE_CULL_MODE, VK_DYNAMIC_STATE_FRONT_FACE, VK_DYNAMIC_STATE_PRIMITIVE_TOPOLOGY, VK_DYNAMIC_STATE_PRIMITIVE_RESTART_ENABLE, VK_DYNAMIC_STATE_DEPTH_TEST_ENABLE, VK_DYNAMIC_STATE_DEPTH_WRITE_ENABLE, VK_DYNAMIC_STATE_DEPTH_COMPARE_OP, VK_DYNAMIC_STATE_STENCIL_TEST_ENABLE, VK_DYNAMIC_STATE_STENCIL_OP, VK_DYNAMIC_STATE_DEPTH_BIAS_ENABLE};
  VkPipelineDynamicStateCreateInfo dy{VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO}; dy.dynamicStateCount = sizeof dynamic / sizeof *dynamic; dy.pDynamicStates = dynamic; VkPipelineRenderingCreateInfo ri{VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO}; ri.colorAttachmentCount = n; ri.pColorAttachmentFormats = f; if (m.depth) ri.depthAttachmentFormat = format(m.depth).format; if (m.stencil) ri.stencilAttachmentFormat = format(m.stencil).format;
  VkGraphicsPipelineCreateInfo g{VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO, &ri}; g.stageCount = p->stages[1].module ? 2 : 1; g.pStages = s; g.pVertexInputState = &in; g.pInputAssemblyState = &as; g.pViewportState = &vp; g.pRasterizationState = &r; g.pMultisampleState = &ms; g.pDepthStencilState = &ds; g.pColorBlendState = &cb; g.pDynamicState = &dy; g.layout = p->layout; return d->good(d->CreateGraphicsPipelines(d->device, 0, 1, &g, nullptr, &x)) ? x : x = 0;
}
}  // namespace metal
