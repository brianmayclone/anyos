/* SPDX-License-Identifier: MIT
 * Pictures of Vulkan in a window of anyOS, see docs/graphics-api.md.
 *
 * Put a VkWindowANYOS into pNext of VkHeadlessSurfaceCreateInfoEXT. The surface
 * and its swapchains then work as in every Vulkan program. The library calls
 * the functions only from within calls for this surface, on the same thread. */
#pragma once
#include <stdint.h>
#include <vulkan/vulkan_core.h>

#define VK_STRUCTURE_TYPE_WINDOW_ANYOS ((VkStructureType)0x59564e41)

typedef struct VkWindowANYOS {
   VkStructureType sType;
   const void *pNext;
   /* Handed to both functions */
   void *window;
   /* The present size of the picture area in pixels */
   void (*size)(void *window, uint32_t *width, uint32_t *height);
   /* A finished picture: 32 bits per pixel as 0xAARRGGBB, stride in bytes. The
    * memory is valid until the function returns. Returns 0 if the picture no
    * longer fits the window, then the program hears VK_ERROR_OUT_OF_DATE_KHR.
    * With VK_PRESENT_MODE_FIFO_KHR the function should wait for the screen. */
   uint32_t (*show)(void *window, const void *pixels, uint32_t stride, uint32_t width, uint32_t height);
} VkWindowANYOS;
