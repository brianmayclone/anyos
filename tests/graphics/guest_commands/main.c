/* Writes tests/compat/native-vulkan-commands.h: the commands with which a
 * guest opens Vulkan and binds its first queue to timeline 1. MESA is the
 * unpacked source of Mesa 25.0.7.
 * gcc -O1 -ffunction-sections -Wl,--gc-sections -I tests/graphics/guest_commands -I MESA/include \
 *     -I MESA/src/virtio/venus-protocol tests/graphics/guest_commands/main.c -o guest-commands */
#include <stdio.h>
#include <stdlib.h>
#include "vn_ring.h"
#include "vn_protocol_driver_device.h"
#include "vn_protocol_driver_instance.h"

#define ID(type, n) ((type)(uintptr_t)(n))

int main(void)
{
   static uint8_t out[4096];
   struct vn_cs_encoder enc = { out, out + sizeof out };
   VkInstance instance = ID(VkInstance, 1);
   VkPhysicalDevice physical = ID(VkPhysicalDevice, 2);
   VkDevice device = ID(VkDevice, 3);
   VkQueue queue = ID(VkQueue, 4);
   uint32_t count = 1;
   const float priority = 1;

   const VkApplicationInfo app = { .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1 };
   const VkInstanceCreateInfo with = { .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app };
   vn_encode_vkCreateInstance(&enc, 0, &with, NULL, &instance);
   vn_encode_vkEnumeratePhysicalDevices(&enc, 0, instance, &count, &physical);

   const VkDeviceQueueCreateInfo one = {
      .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1, .pQueuePriorities = &priority,
   };
   const VkDeviceCreateInfo info = { .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1, .pQueueCreateInfos = &one };
   vn_encode_vkCreateDevice(&enc, 0, physical, &info, NULL, &device);

   const VkDeviceQueueTimelineInfoMESA timeline = { .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_TIMELINE_INFO_MESA, .ringIdx = 1 };
   const VkDeviceQueueInfo2 first = { .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_INFO_2, .pNext = &timeline };
   vn_encode_vkGetDeviceQueue2(&enc, 0, device, &first, &queue);

   printf("// Written by tests/graphics/guest_commands, do not edit.\nstatic const uint32_t guest_commands[] = {");
   const uint32_t *words = (const uint32_t *)out;
   for (int i = 0; i < (enc.at - out) / 4; i++)
      printf("%s0x%x,", i % 12 ? " " : "\n  ", words[i]);
   printf("\n};\n");
}
