// SPDX-License-Identifier: MIT
// A request for a Vulkan device as a list of parts, and the same request with only some of them.
#ifndef DEVICE_REQUEST_H
#define DEVICE_REQUEST_H
#include <stddef.h>
#include <stdio.h>
#include <vulkan/vulkan_core.h>
#include "device_numbers.h"
#include "device_search.h"

enum { MOST_EXTENSIONS = 256 };
typedef struct { enum { EXTENSION, STRUCTURE, FUNCTION, QUEUES } kind; int number; const char *name; VkBool32 *field; int index; } Part;

static Part parts[MOST_PARTS];
static int count, requests;
static PFN_vkCreateDevice real_create;
static PFN_vkDestroyDevice destroy;
typedef struct { VkPhysicalDevice card; const VkDeviceCreateInfo *info; VkPhysicalDeviceFeatures features; } Request;

static bool time_left(void *data); // the program has the clock
static void asked(int request, int with, int answer); // and says what it does

// The structures of the versions of Vulkan hold many functions, each of which is a part.
static int functions_in(VkStructureType type) {
#define FUNCTIONS(s, first) (int)((sizeof(s) - offsetof(s, first)) / sizeof(VkBool32))
    switch (type) {
    case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES: return FUNCTIONS(VkPhysicalDeviceVulkan11Features, storageBuffer16BitAccess);
    case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES: return FUNCTIONS(VkPhysicalDeviceVulkan12Features, samplerMirrorClampToEdge);
    case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES: return FUNCTIONS(VkPhysicalDeviceVulkan13Features, robustImageAccess);
    case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES: return FUNCTIONS(VkPhysicalDeviceVulkan14Features, globalPriorityQuery);
    default: return 0;
    }
}
static int number_of(const char *name) {
    for (size_t i = 0; i < sizeof NUMBERS / sizeof *NUMBERS; i++)
        if (!strcmp(NUMBERS[i].name, name)) return NUMBERS[i].number;
    return 0;
}
static void add(Part part) {
    if (count < MOST_PARTS) parts[count++] = part;
}
static void add_functions(const char *name, VkBool32 *first, int n) {
    for (int i = 0; i < n; i++) // the padding behind the last one is no function
        if (first[i] == VK_TRUE) add((Part){FUNCTION, 0, name, &first[i], i});
}
static int extension_part(int number) {
    for (int i = 0; number && i < count; i++)
        if (parts[i].kind == EXTENSION && parts[i].number == number) return i;
    return -1;
}
static int number_of_type(VkStructureType type) { return type >= 1000000000 ? (int)((type - 1000000000) / 1000) + 1 : 0; }

static void take_apart(Request *r) {
    const VkDeviceCreateInfo *info = r->info;
    for (uint32_t i = 0; i < info->enabledExtensionCount; i++)
        add((Part){EXTENSION, number_of(info->ppEnabledExtensionNames[i]), info->ppEnabledExtensionNames[i], NULL, 0});
    for (VkBaseOutStructure *s = (void *)info->pNext; s; s = s->pNext) {
        static const char *const versions[] = {"Vulkan 1.1", "Vulkan 1.2", "Vulkan 1.3", "Vulkan 1.4"};
        const int n = functions_in(s->sType);
        if (n) add_functions(versions[(s->sType - VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES) / 2], (VkBool32 *)(s + 1), n);
        else if (extension_part(number_of_type(s->sType)) < 0) add((Part){STRUCTURE, number_of_type(s->sType), NULL, NULL, s->sType});
    }
    add_functions("Vulkan 1.0", (VkBool32 *)&r->features, sizeof r->features / sizeof(VkBool32));
    if (info->queueCreateInfoCount > 1 || (info->queueCreateInfoCount && info->pQueueCreateInfos[0].queueCount > 1))
        add((Part){QUEUES, 0, "more than one queue", NULL, 0});
}
static const char *name_of(const Part *p) {
    static char text[160];
    if (p->kind == STRUCTURE) snprintf(text, sizeof text, "structure %d", p->index);
    else if (p->kind == FUNCTION) snprintf(text, sizeof text, "%s, function %d", p->name, p->index + 1);
    else snprintf(text, sizeof text, "%s", p->name);
    return text;
}

// The request of vkd3d with some of its parts. Nothing of it is changed when this returns.
static int make(void *data, const bool *with) {
    Request *r = data;
    VkDeviceCreateInfo info = *r->info;
    const char *names[MOST_EXTENSIONS];
    bool queues = true;
    info.enabledExtensionCount = 0, info.ppEnabledExtensionNames = names;
    for (int i = 0; i < count; i++) {
        if (parts[i].kind == EXTENSION && with[i] && info.enabledExtensionCount < MOST_EXTENSIONS) names[info.enabledExtensionCount++] = parts[i].name;
        if (parts[i].kind == FUNCTION) *parts[i].field = with[i];
        if (parts[i].kind == QUEUES) queues = with[i];
    }
    VkDeviceQueueCreateInfo one;
    if (!queues) one = info.pQueueCreateInfos[0], one.queueCount = 1, info.queueCreateInfoCount = 1, info.pQueueCreateInfos = &one;
    if (info.pEnabledFeatures) info.pEnabledFeatures = &r->features;

    VkBaseOutStructure *all[MOST_PARTS], *next[MOST_PARTS], **last = (VkBaseOutStructure **)&info.pNext;
    int structures = 0;
    for (VkBaseOutStructure *s = (void *)r->info->pNext; s && structures < MOST_PARTS; s = s->pNext) next[structures] = s->pNext, all[structures++] = s;
    for (int i = 0; i < structures; i++) {
        int part = extension_part(number_of_type(all[i]->sType));
        for (int k = 0; part < 0 && k < count; k++)
            if (parts[k].kind == STRUCTURE && parts[k].index == (int)all[i]->sType) part = k;
        if (part < 0 || with[part]) *last = all[i], last = &all[i]->pNext;
    }
    *last = NULL;
    VkDevice device = VK_NULL_HANDLE;
    const int result = real_create(r->card, &info, NULL, &device);
    if (!result) destroy(device, NULL);
    for (int i = 0; i < structures; i++) all[i]->pNext = next[i];
    for (int i = 0; i < count; i++)
        if (parts[i].kind == FUNCTION) *parts[i].field = VK_TRUE;
    int used = 0;
    for (int i = 0; i < count; i++) used += with[i];
    asked(++requests, used, result);
    return result;
}

// Adds the parts from..to to what works, as many of them as go together with it.
static void grow(Request *r, bool *works, const bool *wanted, int from, int to) {
    bool more[MOST_PARTS], any = false;
    memcpy(more, works, sizeof more);
    for (int i = from; i < to; i++) any |= wanted[i] && !works[i], more[i] |= wanted[i];
    if (!any || !time_left(NULL)) return;
    if (!make(r, more)) memcpy(works, more, sizeof more);
    else if (to - from > 1) grow(r, works, wanted, from, (from + to) / 2), grow(r, works, wanted, (from + to) / 2, to);
}
#endif
