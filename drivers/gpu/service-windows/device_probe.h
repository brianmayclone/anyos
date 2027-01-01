/* SPDX-License-Identifier: MIT */
#pragma once
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

/* A queue family may provide transfer or compute alone. Prefer a single
 * family usable for both drawing and compute, then one for drawing. */
static uint32_t drawing_family(PFN_vkGetPhysicalDeviceQueueFamilyProperties query, VkPhysicalDevice card)
{
   uint32_t count = 0;
   query(card, &count, NULL);
   if (!count || count > 4096)
      return UINT32_MAX;
   VkQueueFamilyProperties *families = calloc(count, sizeof(*families));
   if (!families)
      return UINT32_MAX;
   uint32_t available = count, chosen = UINT32_MAX;
   query(card, &available, families);
   for (uint32_t i = 0; i < available && i < count; ++i) {
      VkQueueFlags flags = families[i].queueFlags;
      if (!families[i].queueCount || !(flags & VK_QUEUE_GRAPHICS_BIT))
         continue;
      if (chosen == UINT32_MAX)
         chosen = i;
      if (flags & VK_QUEUE_COMPUTE_BIT) {
         chosen = i;
         break;
      }
   }
   free(families);
   return chosen;
}

/* Probe the first device as before. Venus creates its own instance and
 * devices later, with the queues requested by the client. */
static bool probe_device(PFN_vkGetInstanceProcAddr get, VkInstance instance, bool *cpu)
{
#define GET(name) PFN_##name name = (PFN_##name)(void *)get(instance, #name)
   GET(vkEnumeratePhysicalDevices);
   GET(vkGetPhysicalDeviceProperties);
   GET(vkGetPhysicalDeviceQueueFamilyProperties);
   GET(vkCreateDevice);
   GET(vkDestroyDevice);
#undef GET
   if (!vkEnumeratePhysicalDevices || !vkGetPhysicalDeviceProperties ||
       !vkGetPhysicalDeviceQueueFamilyProperties || !vkCreateDevice || !vkDestroyDevice) {
      fprintf(stderr, "graphics service: incomplete Vulkan device interface\n");
      return false;
   }
   uint32_t count = 1;
   VkPhysicalDevice card = NULL;
   VkResult result = vkEnumeratePhysicalDevices(instance, &count, &card);
   if ((result && result != VK_INCOMPLETE) || !count || !card) {
      fprintf(stderr, "graphics service: the driver has no card, %d\n", result);
      return false;
   }
   /* A truncated list may still contain a GPU after the first CPU. */
   const bool only_device = result == VK_SUCCESS;
   VkPhysicalDeviceProperties about;
   vkGetPhysicalDeviceProperties(card, &about);
   uint32_t family = drawing_family(vkGetPhysicalDeviceQueueFamilyProperties, card);
   if (family == UINT32_MAX) {
      fprintf(stderr, "graphics service: %s has no usable graphics queue\n", about.deviceName);
      return false;
   }
   const float priority = 1;
   const VkDeviceQueueCreateInfo queue = {
      .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueFamilyIndex = family,
      .queueCount = 1, .pQueuePriorities = &priority,
   };
   const VkDeviceCreateInfo wanted = {
      .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1, .pQueueCreateInfos = &queue,
   };
   VkDevice device;
   result = vkCreateDevice(card, &wanted, NULL, &device);
   if (result) {
      fprintf(stderr, "graphics service: %s makes no device, %d (queue family %u)\n", about.deviceName, result, family);
      return false;
   }
   vkDestroyDevice(device, NULL);
   if (cpu)
      *cpu = only_device && about.deviceType == VK_PHYSICAL_DEVICE_TYPE_CPU;
   fprintf(stderr, "graphics service: %s is ready (queue family %u)\n", about.deviceName, family);
   return true;
}
