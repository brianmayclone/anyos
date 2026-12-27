/* Let many threads build pipelines at the same time. Each thread of a program
 * gets a command ring of its own, and the kernel only gives out a few. The
 * other threads have to share one, not fail or wait for ever.
 *
 * Usage: many_threads [THREADS [kill]]. With "kill" the program ends itself
 * while its threads hold all rings; run it again afterwards.
 * "MANY THREADS PASS" is the last line of a
 * good run. vulkan_probe/build.sh links it with the driver of anyOS. */
#define VK_NO_PROTOTYPES
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <vulkan/vulkan_core.h>
#include "square.comp.h"

#define FUNCTIONS(F) \
  F(EnumeratePhysicalDevices) F(CreateDevice) F(CreateDescriptorSetLayout) F(CreatePipelineLayout) \
  F(CreateShaderModule) F(CreateComputePipelines) F(DestroyPipeline) F(DestroyDevice) F(DestroyInstance)
#define DECLARE(name) static PFN_vk##name vk##name;
FUNCTIONS(DECLARE)
PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance, const char *);

static void fail(const char *what, int code) {
  printf("MANY THREADS FAIL %s (%d)\n", what, code);
  _exit(1);
}
#define DO(call) do { VkResult r_ = (call); if (r_ != VK_SUCCESS) fail(#call, r_); } while (0)

static VkDevice device;
static VkPipelineLayout layout;
static VkShaderModule module;
static pthread_barrier_t together;
static int built, refused, killed, finished;

static VkResult build(void) {
  VkPipeline pipeline = 0;
  VkResult r = vkCreateComputePipelines(device, 0, 1, &(VkComputePipelineCreateInfo){
      VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO, .layout = layout, .stage = {
      VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = VK_SHADER_STAGE_COMPUTE_BIT,
      .module = module, .pName = "main"}}, 0, &pipeline);
  if (r == VK_SUCCESS) vkDestroyPipeline(device, pipeline, 0);
  return r;
}

static void *work(void *unused) {
  pthread_barrier_wait(&together);
  VkResult r = build();
  if (r == VK_SUCCESS) __atomic_add_fetch(&built, 1, __ATOMIC_SEQ_CST);
  else if (r == VK_ERROR_OUT_OF_HOST_MEMORY) __atomic_add_fetch(&refused, 1, __ATOMIC_SEQ_CST);
  else fail("vkCreateComputePipelines", r);
  if (killed) pthread_barrier_wait(&together);
  /* The ring goes with its thread, so keep all threads until the last is done. */
  pthread_barrier_wait(&together);
  return unused;
}

static void *watch(void *unused) {
  sleep(20);
  /* An app that contains this test lives on. */
  if (__atomic_load_n(&finished, __ATOMIC_SEQ_CST)) return unused;
  printf("MANY THREADS %d built, %d refused\n", built, refused);
  fail("some threads still wait", 0);
  return unused;
}

int main(int argc, char **argv) {
  int threads = argc > 1 ? atoi(argv[1]) : 100;
  killed = argc > 2;
  VkInstance instance;
  VkPhysicalDevice card;
  pthread_t guard, *all = calloc(threads, sizeof *all);
  setvbuf(stdout, 0, _IOLBF, 0);
  PFN_vkCreateInstance create = (PFN_vkCreateInstance)vk_icdGetInstanceProcAddr(0, "vkCreateInstance");
  DO(create(&(VkInstanceCreateInfo){VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo =
      &(VkApplicationInfo){VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1}}, 0, &instance));
#define LOAD(name) if (!(vk##name = (PFN_vk##name)vk_icdGetInstanceProcAddr(instance, "vk" #name))) fail("vk" #name, 0);
  FUNCTIONS(LOAD)
  uint32_t n = 1;
  if (vkEnumeratePhysicalDevices(instance, &n, &card) < 0 || !n) fail("no device", 0);
  float first = 1;
  DO(vkCreateDevice(card, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
      .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
      .queueCount = 1, .pQueuePriorities = &first}}, 0, &device));
  VkDescriptorSetLayout slots;
  DO(vkCreateDescriptorSetLayout(device, &(VkDescriptorSetLayoutCreateInfo){
      VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 1, .pBindings = &(VkDescriptorSetLayoutBinding){
      0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT}}, 0, &slots));
  DO(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
      .setLayoutCount = 1, .pSetLayouts = &slots}, 0, &layout));
  DO(vkCreateShaderModule(device, &(VkShaderModuleCreateInfo){VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
      .codeSize = sizeof square_comp, .pCode = square_comp}, 0, &module));
  pthread_create(&guard, 0, watch, 0);
  pthread_barrier_init(&together, 0, threads + killed);
  for (int i = 0; i < threads; i++)
    if (pthread_create(&all[i], 0, work, 0)) fail("pthread_create", i);
  if (killed) {
    pthread_barrier_wait(&together);
    pthread_barrier_wait(&together);
    printf("MANY THREADS %d built, ending with their rings\n", built);
    raise(SIGKILL);
  }
  for (int i = 0; i < threads; i++) pthread_join(all[i], 0);
  printf("MANY THREADS %d built, %d refused\n", built, refused);
  if (built != threads) fail("some threads got no pipeline", refused);
  /* The rings of the threads are free again. */
  built = refused = 0;
  pthread_barrier_init(&together, 0, 2);
  pthread_create(&all[0], 0, work, 0);
  pthread_barrier_wait(&together);
  pthread_barrier_wait(&together);
  pthread_join(all[0], 0);
  if (built != 1) fail("a later thread got no ring", refused);
  DO(build());
  vkDestroyDevice(device, 0);
  vkDestroyInstance(instance, 0);
  __atomic_store_n(&finished, 1, __ATOMIC_SEQ_CST);
  printf("MANY THREADS PASS\n");
  return 0;
}
