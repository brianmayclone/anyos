// Pipelines: translated functions together with everything Vulkan wants to know beforehand.
#pragma once
#include "device.h"
#include <map>
#include <string>
#include <vector>

namespace metal {
/// One place for a texture or sampler in a function.
struct Place { char what; uint32_t index, binding; std::string shape; char kind; uint64_t fixed; };  // what: texture 't', image 'i', sampler 's', fixed sampler 'f', target that is read 'c', target as an image for a kernel 'b'
VkDescriptorType descriptor(const Place &p);
struct Stage { VkShaderModule module = 0; VkDescriptorSetLayout set = 0; std::vector<Place> places; std::vector<uint32_t> group; Buffer *constants = nullptr; uint32_t group_memory = 0, block = 0; std::string name; uint32_t buffers = 0, told = 0; };  // bytes of an imageblock for each pixel; bits: buffers that the function takes, and those that a message named as missing
struct Pipeline : Object {
  Pipeline() : Object(Kind::Pipeline) {}
  Stage stages[2]; VkPipelineLayout layout = 0; bool kernel = false; MXEMetalPipeline made{};
  std::mutex lock; std::map<std::vector<uint32_t>, VkPipeline> all;  // Vulkan fixes more than Metal, so there can be several
  bool fetches = false;  // reads the targets it writes to
  uint32_t vertex_buffers = 0;  // a bit for each buffer with attributes
};
Pipeline *pipeline(const MXEMetalPipeline &m, std::string &error);
void release(Pipeline *p);
VkPipeline for_group(Pipeline *p, const uint32_t threads[3], uint32_t memory_words);
VkPipeline for_primitive(Pipeline *p, VkPrimitiveTopology t, bool lines, bool clamps);
}  // namespace metal
