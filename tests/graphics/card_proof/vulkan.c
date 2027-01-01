// SPDX-License-Identifier: MIT
// Vulkan through the loader vulkan-1.dll, as any Windows program does it.
// PROOF_DEVICE chooses a device by its number, otherwise it is the first real card.
#include "proof.h"
#define VK_NO_PROTOTYPES
#define VK_USE_PLATFORM_WIN32_KHR
#include <vulkan/vulkan.h>
#include "cube.vert.h"
#include "cube.frag.h"
#include "work.vert.h"
#include "work.frag.h"

const char API[] = "Vulkan";
#undef TRY
#define TRY(x) do { VkResult r_ = (x); if (r_ != VK_SUCCESS) return say("FAIL vulkan.c:%d result %d %s", __LINE__, r_, #x), 0; } while (0)

#define OF_INSTANCE(F) F(EnumeratePhysicalDevices) F(GetPhysicalDeviceProperties) F(GetPhysicalDeviceQueueFamilyProperties) \
    F(GetPhysicalDeviceMemoryProperties) F(CreateDevice) F(GetDeviceProcAddr) F(CreateWin32SurfaceKHR) \
    F(GetPhysicalDeviceSurfaceSupportKHR) F(GetPhysicalDeviceSurfaceCapabilitiesKHR) F(GetPhysicalDeviceSurfaceFormatsKHR) \
    F(DestroySurfaceKHR) F(DestroyInstance)
#define OF_DEVICE(F) F(GetDeviceQueue) F(CreateBuffer) F(GetBufferMemoryRequirements) F(AllocateMemory) F(BindBufferMemory) \
    F(MapMemory) F(CreateImage) F(GetImageMemoryRequirements) F(BindImageMemory) F(CreateImageView) F(CreateRenderPass) \
    F(CreateFramebuffer) F(CreateShaderModule) F(CreatePipelineLayout) F(CreateGraphicsPipelines) F(CreateCommandPool) \
    F(AllocateCommandBuffers) F(BeginCommandBuffer) F(EndCommandBuffer) F(CmdBindPipeline) F(CmdPushConstants) F(CmdDraw) \
    F(CmdBeginRenderPass) F(CmdEndRenderPass) F(CmdCopyImageToBuffer) F(CmdBlitImage) F(CmdPipelineBarrier) F(CreateFence) \
    F(CreateSemaphore) F(QueueSubmit) F(WaitForFences) F(ResetFences) F(DeviceWaitIdle) F(DestroyDevice) \
    F(CreateSwapchainKHR) F(GetSwapchainImagesKHR) F(AcquireNextImageKHR) F(QueuePresentKHR) F(DestroySwapchainKHR)
#define DECLARE(name) static PFN_vk##name vk##name;
OF_INSTANCE(DECLARE) OF_DEVICE(DECLARE)

enum { MOST_IMAGES = 8 };
typedef struct { VkImage image; VkImageView view; } Picture;
typedef struct { VkRenderPass pass; VkFramebuffer frame; VkPipeline pipeline; VkImage image; uint32_t w, h; VkBuffer copy; void *at; } Target;
static VkInstance instance;
static VkPhysicalDevice card;
static VkDevice device;
static VkQueue queue;
static VkSurfaceKHR surface;
static VkSwapchainKHR chain;
static VkImage shown[MOST_IMAGES];
static VkPipelineLayout layout;
static VkCommandBuffer list;
static VkFence fence;
static VkSemaphore free_image, drawn[MOST_IMAGES];
static Target scene, work;

static int memory(VkMemoryRequirements need, VkMemoryPropertyFlags wanted, VkDeviceMemory *out) {
    VkPhysicalDeviceMemoryProperties all;
    vkGetPhysicalDeviceMemoryProperties(card, &all);
    for (uint32_t i = 0; i < all.memoryTypeCount; i++)
        if (need.memoryTypeBits >> i & 1 && (all.memoryTypes[i].propertyFlags & wanted) == wanted) {
            TRY(vkAllocateMemory(device, &(VkMemoryAllocateInfo){VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, 0, need.size, i}, 0, out));
            return 1;
        }
    return say("FAIL no memory of kind %x", wanted), 0;
}
static int picture(uint32_t w, uint32_t h, VkFormat format, VkImageUsageFlags usage, VkImageAspectFlags aspect, Picture *out) {
    VkMemoryRequirements need;
    VkDeviceMemory m;
    TRY(vkCreateImage(device, &(VkImageCreateInfo){VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, .imageType = VK_IMAGE_TYPE_2D, .format = format,
        .extent = {w, h, 1}, .mipLevels = 1, .arrayLayers = 1, .samples = 1, .usage = usage}, 0, &out->image));
    vkGetImageMemoryRequirements(device, out->image, &need);
    NEED(memory(need, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, &m));
    TRY(vkBindImageMemory(device, out->image, m, 0));
    TRY(vkCreateImageView(device, &(VkImageViewCreateInfo){VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .image = out->image,
        .viewType = VK_IMAGE_VIEW_TYPE_2D, .format = format, .subresourceRange = {aspect, 0, 1, 0, 1}}, 0, &out->view));
    return 1;
}
static int shader(VkShaderStageFlagBits kind, const uint32_t *code, size_t size, VkPipelineShaderStageCreateInfo *out) {
    *out = (VkPipelineShaderStageCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .stage = kind, .pName = "main"};
    TRY(vkCreateShaderModule(device, &(VkShaderModuleCreateInfo){VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO, .codeSize = size,
        .pCode = code}, 0, &out->module));
    return 1;
}
static int target(Target *t, uint32_t w, uint32_t h, VkFormat format, int deep, VkPipelineShaderStageCreateInfo stages[2]) {
    Picture color, depth = {0};
    VkMemoryRequirements need;
    VkDeviceMemory m;
    t->w = w, t->h = h;
    NEED(picture(w, h, format, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT, VK_IMAGE_ASPECT_COLOR_BIT, &color));
    if (deep) NEED(picture(w, h, VK_FORMAT_D32_SFLOAT, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT, VK_IMAGE_ASPECT_DEPTH_BIT, &depth));
    t->image = color.image;
    const VkAttachmentDescription parts[2] = {
        {0, format, 1, VK_ATTACHMENT_LOAD_OP_CLEAR, VK_ATTACHMENT_STORE_OP_STORE, VK_ATTACHMENT_LOAD_OP_DONT_CARE,
         VK_ATTACHMENT_STORE_OP_DONT_CARE, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL},
        {0, VK_FORMAT_D32_SFLOAT, 1, VK_ATTACHMENT_LOAD_OP_CLEAR, VK_ATTACHMENT_STORE_OP_DONT_CARE, VK_ATTACHMENT_LOAD_OP_DONT_CARE,
         VK_ATTACHMENT_STORE_OP_DONT_CARE, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL}};
    const VkAttachmentReference to = {0, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL}, far_away = {1, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL};
    const VkSubpassDescription sub = {.colorAttachmentCount = 1, .pColorAttachments = &to, .pDepthStencilAttachment = deep ? &far_away : NULL};
    const VkSubpassDependency after = {0, VK_SUBPASS_EXTERNAL, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
        VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT, 0};
    TRY(vkCreateRenderPass(device, &(VkRenderPassCreateInfo){VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO, .attachmentCount = 1 + !!deep,
        .pAttachments = parts, .subpassCount = 1, .pSubpasses = &sub, .dependencyCount = 1, .pDependencies = &after}, 0, &t->pass));
    const VkImageView views[2] = {color.view, depth.view};
    TRY(vkCreateFramebuffer(device, &(VkFramebufferCreateInfo){VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO, .renderPass = t->pass,
        .attachmentCount = 1 + !!deep, .pAttachments = views, .width = w, .height = h, .layers = 1}, 0, &t->frame));
    const VkViewport view = {0, 0, w, h, 0, 1};
    const VkRect2D all = {{0, 0}, {w, h}};
    const VkPipelineColorBlendAttachmentState plain = {.colorWriteMask = format == VK_FORMAT_R32_UINT ? VK_COLOR_COMPONENT_R_BIT : 15};
    TRY(vkCreateGraphicsPipelines(device, 0, 1, &(VkGraphicsPipelineCreateInfo){
        VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO, .stageCount = 2, .pStages = stages,
        .pVertexInputState = &(VkPipelineVertexInputStateCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO},
        .pInputAssemblyState = &(VkPipelineInputAssemblyStateCreateInfo){
            VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO, .topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST},
        .pViewportState = &(VkPipelineViewportStateCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, 0, 0, 1, &view, 1, &all},
        .pRasterizationState = &(VkPipelineRasterizationStateCreateInfo){
            VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO, .lineWidth = 1},
        .pMultisampleState = &(VkPipelineMultisampleStateCreateInfo){
            VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO, .rasterizationSamples = 1},
        .pDepthStencilState = &(VkPipelineDepthStencilStateCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO,
            .depthTestEnable = deep, .depthWriteEnable = deep, .depthCompareOp = VK_COMPARE_OP_LESS},
        .pColorBlendState = &(VkPipelineColorBlendStateCreateInfo){
            VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO, .attachmentCount = 1, .pAttachments = &plain},
        .layout = layout, .renderPass = t->pass}, 0, &t->pipeline));
    TRY(vkCreateBuffer(device, &(VkBufferCreateInfo){VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size = (VkDeviceSize)w * h * 4,
        .usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT}, 0, &t->copy));
    vkGetBufferMemoryRequirements(device, t->copy, &need);
    NEED(memory(need, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, &m));
    TRY(vkBindBufferMemory(device, t->copy, m, 0));
    TRY(vkMapMemory(device, m, 0, VK_WHOLE_SIZE, 0, &t->at));
    return 1;
}

static int choose(void) {
    VkPhysicalDevice all[16];
    uint32_t count = 16, best = 0;
    TRY(vkEnumeratePhysicalDevices(instance, &count, all));
    NEED(count);
    int score = -1;
    const char *wanted = getenv("PROOF_DEVICE");
    for (uint32_t i = 0; i < count; i++) {
        VkPhysicalDeviceProperties p;
        vkGetPhysicalDeviceProperties(all[i], &p);
        say("device %u \"%s\" %04x:%04x kind %d", i, p.deviceName, p.vendorID, p.deviceID, p.deviceType);
        const int own = wanted ? (uint32_t)atoi(wanted) == i : p.deviceType == VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU ? 3 :
            p.deviceType == VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU ? 2 : p.deviceType == VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU;
        if (own > score) score = own, best = i;
    }
    card = all[best];
    VkPhysicalDeviceProperties p;
    vkGetPhysicalDeviceProperties(card, &p);
    char more[96];
    snprintf(more, sizeof more, "Vulkan %u.%u.%u, driver %08x, kind %d", VK_API_VERSION_MAJOR(p.apiVersion), VK_API_VERSION_MINOR(p.apiVersion),
             VK_API_VERSION_PATCH(p.apiVersion), p.driverVersion, p.deviceType);
    use_card(p.deviceName, p.vendorID, p.deviceID, more);
    return 1;
}
static int swapchain(void) {
    VkSurfaceCapabilitiesKHR can;
    VkSurfaceFormatKHR formats[64];
    uint32_t count = 64, images = MOST_IMAGES, use = 0;
    TRY(vkGetPhysicalDeviceSurfaceCapabilitiesKHR(card, surface, &can));
    VkResult r = vkGetPhysicalDeviceSurfaceFormatsKHR(card, surface, &count, formats);
    NEED((r == VK_SUCCESS || r == VK_INCOMPLETE) && count);
    for (uint32_t i = 0; i < count; i++)
        if (formats[i].format == VK_FORMAT_B8G8R8A8_UNORM || formats[i].format == VK_FORMAT_R8G8B8A8_UNORM) { use = i; break; }
    NEED(can.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_DST_BIT);
    TRY(vkCreateSwapchainKHR(device, &(VkSwapchainCreateInfoKHR){VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR, .surface = surface,
        .minImageCount = can.minImageCount < 2 ? 2 : can.minImageCount, .imageFormat = formats[use].format, .imageColorSpace = formats[use].colorSpace,
        .imageExtent = {WIDTH, HEIGHT}, .imageArrayLayers = 1, .imageUsage = VK_IMAGE_USAGE_TRANSFER_DST_BIT,
        .preTransform = can.currentTransform, .compositeAlpha = VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR,
        .presentMode = VK_PRESENT_MODE_FIFO_KHR, .clipped = VK_TRUE}, 0, &chain));
    TRY(vkGetSwapchainImagesKHR(device, chain, &images, shown));
    const VkSemaphoreCreateInfo s = {VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    TRY(vkCreateSemaphore(device, &s, 0, &free_image));
    for (uint32_t i = 0; i < images; i++) TRY(vkCreateSemaphore(device, &s, 0, &drawn[i]));
    return 1;
}

int api_start(HWND window) {
    HMODULE module = LoadLibraryA("vulkan-1.dll");
    NEED(module);
    PFN_vkGetInstanceProcAddr get = (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(module, "vkGetInstanceProcAddr");
    PFN_vkCreateInstance create = get ? (PFN_vkCreateInstance)get(NULL, "vkCreateInstance") : NULL;
    NEED(create);
    const char *with[] = {VK_KHR_SURFACE_EXTENSION_NAME, VK_KHR_WIN32_SURFACE_EXTENSION_NAME}, *chains = VK_KHR_SWAPCHAIN_EXTENSION_NAME;
    const VkApplicationInfo me = {VK_STRUCTURE_TYPE_APPLICATION_INFO, .pApplicationName = "proof", .apiVersion = VK_API_VERSION_1_0};
    TRY(create(&(VkInstanceCreateInfo){VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &me, .enabledExtensionCount = 2,
        .ppEnabledExtensionNames = with}, 0, &instance));
#define LOAD(name) NEED(vk##name = (PFN_vk##name)get(instance, "vk" #name));
#define LOAD_DEVICE(name) NEED(vk##name = (PFN_vk##name)vkGetDeviceProcAddr(device, "vk" #name));
    OF_INSTANCE(LOAD)
    NEED(choose());
    TRY(vkCreateWin32SurfaceKHR(instance, &(VkWin32SurfaceCreateInfoKHR){VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR,
        .hinstance = GetModuleHandleA(NULL), .hwnd = window}, 0, &surface));
    VkQueueFamilyProperties families[16];
    uint32_t count = 16, family = ~0u;
    vkGetPhysicalDeviceQueueFamilyProperties(card, &count, families);
    for (uint32_t i = count; i--;) {
        VkBool32 shows = VK_FALSE;
        vkGetPhysicalDeviceSurfaceSupportKHR(card, i, surface, &shows);
        if (shows && families[i].queueFlags & VK_QUEUE_GRAPHICS_BIT) family = i;
    }
    NEED(family != ~0u);
    const float first = 1;
    TRY(vkCreateDevice(card, &(VkDeviceCreateInfo){VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
        .pQueueCreateInfos = &(VkDeviceQueueCreateInfo){VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueFamilyIndex = family,
            .queueCount = 1, .pQueuePriorities = &first}, .enabledExtensionCount = 1, .ppEnabledExtensionNames = &chains}, 0, &device));
    OF_DEVICE(LOAD_DEVICE)
    // Whether the card has memory that only it sees. Direct3D 12 asks for that.
    VkPhysicalDeviceMemoryProperties kinds;
    vkGetPhysicalDeviceMemoryProperties(card, &kinds);
    char text[VK_MAX_MEMORY_TYPES * 12 + 1] = "";
    for (uint32_t i = 0, at = 0; i < kinds.memoryTypeCount; i++)
        at += (uint32_t)snprintf(text + at, sizeof text - at, " %u:%x", kinds.memoryTypes[i].heapIndex, kinds.memoryTypes[i].propertyFlags);
    say("kinds of memory, heap and flags:%s", text);
    vkGetDeviceQueue(device, family, 0, &queue);
    VkCommandPool pool;
    TRY(vkCreateCommandPool(device, &(VkCommandPoolCreateInfo){VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        .flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT, .queueFamilyIndex = family}, 0, &pool));
    TRY(vkAllocateCommandBuffers(device, &(VkCommandBufferAllocateInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = pool,
        .commandBufferCount = 1}, &list));
    TRY(vkCreateFence(device, &(VkFenceCreateInfo){VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}, 0, &fence));
    TRY(vkCreatePipelineLayout(device, &(VkPipelineLayoutCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .pushConstantRangeCount = 1,
        .pPushConstantRanges = &(VkPushConstantRange){VK_SHADER_STAGE_ALL_GRAPHICS, 0, sizeof(Constants)}}, 0, &layout));
    VkPipelineShaderStageCreateInfo stages[4];
    NEED(shader(VK_SHADER_STAGE_VERTEX_BIT, cube_vert, sizeof cube_vert, &stages[0]));
    NEED(shader(VK_SHADER_STAGE_FRAGMENT_BIT, cube_frag, sizeof cube_frag, &stages[1]));
    NEED(shader(VK_SHADER_STAGE_VERTEX_BIT, work_vert, sizeof work_vert, &stages[2]));
    NEED(shader(VK_SHADER_STAGE_FRAGMENT_BIT, work_frag, sizeof work_frag, &stages[3]));
    NEED(target(&scene, WIDTH, HEIGHT, VK_FORMAT_R8G8B8A8_UNORM, 1, stages));
    NEED(target(&work, WORK_SIDE, WORK_SIDE, VK_FORMAT_R32_UINT, 0, stages + 2));
    return swapchain();
}

static int draw(const Target *t, const Constants *k, uint32_t corners, uint32_t copies, uint32_t *pixels, int show) {
    uint32_t i = 0;
    if (show) {
        VkResult r = vkAcquireNextImageKHR(device, chain, 20000000000ull, free_image, VK_NULL_HANDLE, &i);
        NEED((r == VK_SUCCESS || r == VK_SUBOPTIMAL_KHR) && i < MOST_IMAGES);
    }
    TRY(vkBeginCommandBuffer(list, &(VkCommandBufferBeginInfo){VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}));
    const VkClearValue clear[2] = {{.color = {.float32 = {0.05f, 0.1f, 0.2f, 1}}}, {.depthStencil = {1, 0}}};
    vkCmdBeginRenderPass(list, &(VkRenderPassBeginInfo){VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO, .renderPass = t->pass, .framebuffer = t->frame,
        .renderArea = {{0, 0}, {t->w, t->h}}, .clearValueCount = 2, .pClearValues = clear}, VK_SUBPASS_CONTENTS_INLINE);
    vkCmdBindPipeline(list, VK_PIPELINE_BIND_POINT_GRAPHICS, t->pipeline);
    vkCmdPushConstants(list, layout, VK_SHADER_STAGE_ALL_GRAPHICS, 0, sizeof *k, k);
    vkCmdDraw(list, corners, copies, 0, 0);
    vkCmdEndRenderPass(list);
    const VkImageSubresourceLayers layer = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    if (pixels) {
        vkCmdCopyImageToBuffer(list, t->image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, t->copy, 1,
            &(VkBufferImageCopy){.imageSubresource = layer, .imageExtent = {t->w, t->h, 1}});
        vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 1,
            &(VkMemoryBarrier){VK_STRUCTURE_TYPE_MEMORY_BARRIER, 0, VK_ACCESS_TRANSFER_WRITE_BIT, VK_ACCESS_HOST_READ_BIT}, 0, 0, 0, 0);
    }
    if (show) {
        VkImageMemoryBarrier b = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, 0, 0, VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_LAYOUT_UNDEFINED,
            VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED, shown[i], {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
        vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, 0, 0, 0, 1, &b);
        // A blit, because the window may have red and blue the other way round.
        const VkImageBlit all = {layer, {{0, 0, 0}, {WIDTH, HEIGHT, 1}}, layer, {{0, 0, 0}, {WIDTH, HEIGHT, 1}}};
        vkCmdBlitImage(list, t->image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, shown[i], VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &all, VK_FILTER_NEAREST);
        b.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT, b.dstAccessMask = 0;
        b.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, b.newLayout = VK_IMAGE_LAYOUT_PRESENT_SRC_KHR;
        vkCmdPipelineBarrier(list, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, 0, 0, 0, 0, 0, 1, &b);
    }
    TRY(vkEndCommandBuffer(list));
    const VkPipelineStageFlags wait = VK_PIPELINE_STAGE_TRANSFER_BIT;
    TRY(vkQueueSubmit(queue, 1, &(VkSubmitInfo){VK_STRUCTURE_TYPE_SUBMIT_INFO, .waitSemaphoreCount = show, .pWaitSemaphores = &free_image,
        .pWaitDstStageMask = &wait, .commandBufferCount = 1, .pCommandBuffers = &list, .signalSemaphoreCount = show,
        .pSignalSemaphores = &drawn[i]}, fence));
    if (show) {
        VkResult r = vkQueuePresentKHR(queue, &(VkPresentInfoKHR){VK_STRUCTURE_TYPE_PRESENT_INFO_KHR, .waitSemaphoreCount = 1,
            .pWaitSemaphores = &drawn[i], .swapchainCount = 1, .pSwapchains = &chain, .pImageIndices = &i});
        NEED(r == VK_SUCCESS || r == VK_SUBOPTIMAL_KHR);
    }
    TRY(vkWaitForFences(device, 1, &fence, VK_TRUE, 20000000000ull));
    TRY(vkResetFences(device, 1, &fence));
    if (pixels) memcpy(pixels, t->at, (size_t)t->w * t->h * 4);
    return 1;
}
int api_scene(float angle, uint32_t *pixels, int show) {
    const Constants k = constants(angle, 1);
    return draw(&scene, &k, CORNERS, CUBES, pixels, show);
}
int api_work(uint32_t rounds, uint32_t seed, uint32_t *pixels) {
    const Constants k = {.rounds = rounds, .seed = seed};
    return draw(&work, &k, 3, 1, pixels, 0);
}
void api_end(void) {
    if (!device) return;
    vkDeviceWaitIdle(device);
    if (chain) vkDestroySwapchainKHR(device, chain, 0);
    vkDestroyDevice(device, 0);
    if (surface) vkDestroySurfaceKHR(instance, surface, 0);
    vkDestroyInstance(instance, 0);
}
