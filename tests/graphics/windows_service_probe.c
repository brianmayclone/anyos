// SPDX-License-Identifier: MIT
// Host model for the first device opened by the Windows graphics service.
// cc -std=c11 -I VULKAN_HEADERS tests/graphics/windows_service_probe.c -o build/service-probe
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan_core.h>
#include "../../drivers/gpu/service-windows/device_probe.h"

#define CHECK(expr) do { if (!(expr)) { fprintf(stderr, "line %d: %s\n", __LINE__, #expr); exit(1); } } while (0)
static char handles[3];
#define INSTANCE ((VkInstance)(void *)&handles[0])
#define FIRST ((VkPhysicalDevice)(void *)&handles[1])
#define DEVICE ((VkDevice)(void *)&handles[2])
static VkQueueFamilyProperties families[4];
static uint32_t family_count, selected;
static unsigned creates, destroys, probes;
static VkResult enumeration, creation;
static bool absent;
static VkPhysicalDeviceType type = VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU;
static const char *missing;

static VKAPI_ATTR VkResult VKAPI_CALL enumerate(VkInstance instance, uint32_t *count, VkPhysicalDevice *out)
{
   CHECK(instance == INSTANCE && count);
   if (enumeration < 0) return enumeration;
   if (!out) {
      *count = absent ? 0 : enumeration == VK_INCOMPLETE ? 2 : 1;
      return VK_SUCCESS;
   }
   CHECK(*count == 1);
   *count = absent ? 0 : 1;
   if (*count) *out = FIRST;
   return enumeration;
}

static VKAPI_ATTR void VKAPI_CALL properties(VkPhysicalDevice card, VkPhysicalDeviceProperties *out)
{
   CHECK(card == FIRST && out);
   *out = (VkPhysicalDeviceProperties){.deviceName = "model", .deviceType = type};
}

static VKAPI_ATTR void VKAPI_CALL queues(VkPhysicalDevice card, uint32_t *count, VkQueueFamilyProperties *out)
{
   CHECK(card == FIRST && count);
   if (!out || *count > family_count) *count = family_count;
   if (out) memcpy(out, families, *count * sizeof *out);
}

static VKAPI_ATTR VkResult VKAPI_CALL create(VkPhysicalDevice card, const VkDeviceCreateInfo *info,
                                             const VkAllocationCallbacks *allocator, VkDevice *out)
{
   CHECK(card == FIRST && !allocator && out && info);
   CHECK(info->sType == VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO && info->queueCreateInfoCount == 1);
   const VkDeviceQueueCreateInfo *q = info->pQueueCreateInfos;
   CHECK(q && q->sType == VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO && q->queueCount == 1);
   CHECK(q->pQueuePriorities && q->pQueuePriorities[0] == 1.0f);
   CHECK(++creates == 1);
   selected = q->queueFamilyIndex;
   if (creation == VK_SUCCESS) *out = DEVICE;
   return creation;
}

static VKAPI_ATTR void VKAPI_CALL destroy(VkDevice device, const VkAllocationCallbacks *allocator)
{
   CHECK(creation == VK_SUCCESS && creates == 1 && device == DEVICE && !allocator);
   CHECK(++destroys == 1);
}

static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL lookup(VkInstance instance, const char *name)
{
   CHECK(instance == INSTANCE && name);
   if (missing && !strcmp(missing, name)) return NULL;
#define MAP(symbol, fn) if (!strcmp(name, #symbol)) return (PFN_vkVoidFunction)(PFN_##symbol)fn
   MAP(vkEnumeratePhysicalDevices, enumerate);
   MAP(vkGetPhysicalDeviceProperties, properties);
   MAP(vkGetPhysicalDeviceQueueFamilyProperties, queues);
   MAP(vkCreateDevice, create);
   MAP(vkDestroyDevice, destroy);
#undef MAP
   return NULL;
}

static void expect(bool success, uint32_t queue)
{
   selected = UINT32_MAX;
   creates = destroys = 0;
   const bool cpu_only = type == VK_PHYSICAL_DEVICE_TYPE_CPU && enumeration == VK_SUCCESS;
   bool cpu = !cpu_only;
   CHECK(probe_device(lookup, INSTANCE, &cpu) == success);
   if (success) CHECK(cpu == cpu_only);
   CHECK(selected == queue && creates == (queue != UINT32_MAX) && destroys == (unsigned)success);
   probes++;
}

int main(void)
{
   const VkQueueFlags both = VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT;
   families[0] = (VkQueueFamilyProperties){.queueCount = 1, .queueFlags = VK_QUEUE_COMPUTE_BIT};
   families[1] = (VkQueueFamilyProperties){.queueCount = 1, .queueFlags = VK_QUEUE_TRANSFER_BIT};
   families[2] = (VkQueueFamilyProperties){.queueCount = 1, .queueFlags = VK_QUEUE_GRAPHICS_BIT};
   families[3] = (VkQueueFamilyProperties){.queueCount = 1, .queueFlags = both};
   expect(false, UINT32_MAX); // no families
   family_count = 2;
   expect(false, UINT32_MAX); // no graphics
   family_count = 3;
   expect(true, 2);
   family_count = 4;
   expect(true, 3);
   type = VK_PHYSICAL_DEVICE_TYPE_CPU;
   expect(true, 3);
   enumeration = VK_INCOMPLETE;
   expect(true, 3); // CPU first, further devices unknown
   enumeration = VK_SUCCESS;
   type = VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU;
   expect(true, 3);
   families[0] = (VkQueueFamilyProperties){.queueCount = 0, .queueFlags = both};
   families[3].queueFlags = VK_QUEUE_GRAPHICS_BIT;
   expect(true, 2); // skip the empty family and take the first of two graphics queues
   families[0].queueCount = 1;
   enumeration = VK_INCOMPLETE;
   expect(true, 0);
   enumeration = VK_ERROR_INITIALIZATION_FAILED;
   expect(false, UINT32_MAX);
   enumeration = VK_SUCCESS;
   absent = true;
   expect(false, UINT32_MAX);
   absent = false;
   creation = VK_ERROR_DEVICE_LOST;
   expect(false, 0);
   creation = VK_SUCCESS;
   const char *symbols[] = {"vkEnumeratePhysicalDevices", "vkGetPhysicalDeviceProperties",
                            "vkGetPhysicalDeviceQueueFamilyProperties", "vkCreateDevice", "vkDestroyDevice"};
   for (size_t i = 0; i < sizeof symbols / sizeof *symbols; ++i) {
      missing = symbols[i];
      expect(false, UINT32_MAX);
   }
   printf("PASS %u Windows graphics service device probes\n", probes);
   return 0;
}
