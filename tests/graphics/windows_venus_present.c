// SPDX-License-Identifier: MIT
#define VK_USE_PLATFORM_WIN32_KHR
#include <windows.h>
#include <vulkan/vulkan.h>
#undef CreateSemaphore
#ifdef TEST_MULTIPLE_INSTANCES
#define COBJMACROS
#include <dxgi.h>
static uint64_t check_adapter(PFN_vkGetInstanceProcAddr get, VkInstance instance,
                              VkPhysicalDevice gpu) {
    VkPhysicalDeviceIDProperties id = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES};
    VkPhysicalDeviceProperties2 p = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                                     .pNext = &id};
    ((PFN_vkGetPhysicalDeviceProperties2)get(instance, "vkGetPhysicalDeviceProperties2"))(gpu, &p);
    if (!id.deviceLUIDValid || id.deviceNodeMask != 1) ExitProcess(72);
    uint64_t luid;
    __builtin_memcpy(&luid, id.deviceLUID, sizeof luid);
    const GUID iid = {0x770aae78,0xf26f,0x4dba,{0xa8,0x29,0x25,0x3c,0x83,0xd1,0xb3,0x87}};
    HMODULE dxgi = LoadLibraryA("dxgi.dll");
    HRESULT (*factory)(REFIID, void **) = (void *)GetProcAddress(dxgi, "CreateDXGIFactory1");
    IDXGIFactory1 *f = NULL;
    if (!factory || factory(&iid, (void **)&f) || !f) ExitProcess(73);
    unsigned matches = 0;
    for (unsigned i = 0; i < 16; ++i) {
        IDXGIAdapter1 *a = NULL;
        HRESULT hr = IDXGIFactory1_EnumAdapters1(f, i, &a);
        if (hr == DXGI_ERROR_NOT_FOUND) break;
        if (hr || !a) ExitProcess(74);
        DXGI_ADAPTER_DESC1 desc;
        if (IDXGIAdapter1_GetDesc1(a, &desc)) ExitProcess(75);
        uint64_t found;
        __builtin_memcpy(&found, &desc.AdapterLuid, sizeof found);
        if (found == luid) {
            if (desc.VendorId != p.properties.vendorID || desc.DeviceId != p.properties.deviceID ||
                (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) ExitProcess(76);
            ++matches;
        }
        IDXGIAdapter1_Release(a);
    }
    IDXGIFactory1_Release(f);
    FreeLibrary(dxgi);
    if (matches != 1 || !luid) ExitProcess(77);
    return luid;
}
#endif
static void logcode(const char *s, unsigned v) {
    char b[96];
    unsigned j = 0;
    while (*s)
        b[j++] = *s++;
    for (int i = 28; i >= 0; i -= 4)
        b[j++] = "0123456789abcdef"[(v >> i) & 15];
    b[j++] = '\n';
    DWORD n;
    WriteFile(GetStdHandle(-11), b, j, &n, NULL);
}
void mainCRTStartup(void) {
    // Select the sibling ICD for this test process only.
    wchar_t path[MAX_PATH];
    DWORD npath = GetModuleFileNameW(NULL, path, MAX_PATH);
    if (!npath || npath >= MAX_PATH)
        ExitProcess(27);
    while (npath && path[npath - 1] != L'\\' && path[npath - 1] != L'/')
        --npath;
    static const wchar_t manifest[] = L"venus.json";
    if (!npath || npath + ARRAYSIZE(manifest) > MAX_PATH)
        ExitProcess(28);
    for (unsigned j = 0; j < ARRAYSIZE(manifest); ++j)
        path[npath + j] = manifest[j];
    if (!SetEnvironmentVariableW(L"VK_DRIVER_FILES", path))
        ExitProcess(29);
    HMODULE lib = LoadLibraryA("vulkan-1.dll");
    if (!lib)
        ExitProcess(10);
    PFN_vkGetInstanceProcAddr get = (void *)GetProcAddress(lib, "vkGetInstanceProcAddr");
    if (!get)
        ExitProcess(11);
    PFN_vkCreateInstance create = (void *)get(NULL, "vkCreateInstance");
    if (!create)
        ExitProcess(26);
    VkApplicationInfo app = {.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
                             .pApplicationName = "Venus test",
                             .apiVersion = VK_API_VERSION_1_3};
    const char *iext[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    VkInstanceCreateInfo ci = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
                               .pApplicationInfo = &app,
                               .enabledExtensionCount = 2,
                               .ppEnabledExtensionNames = iext};
    VkInstance instance = NULL;
    VkResult r = create(&ci, NULL, &instance);
    logcode("PROBE Create ", r);
    if (r)
        ExitProcess(12);
    PFN_vkEnumeratePhysicalDevices enumerate = (void *)get(instance, "vkEnumeratePhysicalDevices");
    PFN_vkGetPhysicalDeviceProperties props =
        (void *)get(instance, "vkGetPhysicalDeviceProperties");
    uint32_t count = 8;
    VkPhysicalDevice list[8];
    r = enumerate(instance, &count, list);
    logcode("PROBE Enumerate ", r);
    logcode("PROBE Count ", count);
    if (r || !count)
        ExitProcess(13);
    VkPhysicalDeviceProperties p;
    props(list[0], &p);
    logcode("PROBE Vendor ", p.vendorID);
    logcode("PROBE device ", p.deviceID);
    logcode("PROBE type ", p.deviceType);
    logcode("PROBE API ", p.apiVersion);
    static VkExtensionProperties extensions[512];
    uint32_t extension_count = ARRAYSIZE(extensions);
    PFN_vkEnumerateDeviceExtensionProperties list_ext =
        (void *)get(instance, "vkEnumerateDeviceExtensionProperties");
    if (list_ext(list[0], NULL, &extension_count, extensions) != VK_SUCCESS)
        ExitProcess(30);
    int has_budget = 0;
    for (unsigned j = 0; j < extension_count; j++) {
        const char *name = extensions[j].extensionName;
        const char *match = VK_EXT_MEMORY_BUDGET_EXTENSION_NAME;
        while (*match && *match == *name) {
            name++;
            match++;
        }
        if (!*match && !*name)
            has_budget = 1;
    }
    logcode("PROBE memory_budget ", has_budget);
    if (has_budget) {
        VkPhysicalDeviceMemoryBudgetPropertiesEXT budget = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_BUDGET_PROPERTIES_EXT};
        VkPhysicalDeviceMemoryProperties2 heaps = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_PROPERTIES_2, .pNext = &budget};
        PFN_vkGetPhysicalDeviceMemoryProperties2 get_heaps =
            (void *)get(instance, "vkGetPhysicalDeviceMemoryProperties2");
        get_heaps(list[0], &heaps);
        if (!heaps.memoryProperties.memoryHeapCount)
            ExitProcess(31);
        for (unsigned j = 0; j < heaps.memoryProperties.memoryHeapCount; j++) {
            VkDeviceSize size = heaps.memoryProperties.memoryHeaps[j].size;
            logcode("PROBE heap MiB ", size >> 20);
            logcode("PROBE budget MiB ", budget.heapBudget[j] >> 20);
            logcode("PROBE usage MiB ", budget.heapUsage[j] >> 20);
            if (!budget.heapBudget[j] || budget.heapBudget[j] > size)
                ExitProcess(32);
        }
    }
    VkQueueFamilyProperties qprops[16];
    uint32_t n = 16, i = 0;
    ((PFN_vkGetPhysicalDeviceQueueFamilyProperties)get(
        instance, "vkGetPhysicalDeviceQueueFamilyProperties"))(list[0], &n, qprops);
    for (; i < n; i++)
        if (qprops[i].queueFlags & VK_QUEUE_GRAPHICS_BIT)
            break;
    if (i == n)
        ExitProcess(14);
    float priority = 1.0f;
    VkDeviceQueueCreateInfo qci = {.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
                                   .queueFamilyIndex = i,
                                   .queueCount = 1,
                                   .pQueuePriorities = &priority};
    const char *dext[] = {"VK_KHR_swapchain",
#ifdef TEST_EXTERNAL_MEMORY
                          VK_KHR_EXTERNAL_MEMORY_WIN32_EXTENSION_NAME,
                          VK_KHR_EXTERNAL_SEMAPHORE_WIN32_EXTENSION_NAME,
#endif
                          VK_EXT_MEMORY_BUDGET_EXTENSION_NAME};
    VkDeviceCreateInfo dci = {.sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
                              .queueCreateInfoCount = 1,
                              .pQueueCreateInfos = &qci,
                              .enabledExtensionCount = ARRAYSIZE(dext) - 1 + has_budget,
                              .ppEnabledExtensionNames = dext};
    VkDevice dev = NULL;
    r = ((PFN_vkCreateDevice)get(instance, "vkCreateDevice"))(list[0], &dci, NULL, &dev);
    logcode("PROBE Device ", r);
    if (r)
        ExitProcess(15);
    VkQueue q = NULL;
    ((PFN_vkGetDeviceQueue)get(instance, "vkGetDeviceQueue"))(dev, i, 0, &q);
    if (!q)
        ExitProcess(16);
    r = ((PFN_vkQueueWaitIdle)get(instance, "vkQueueWaitIdle"))(q);
    logcode("PROBE Idle ", r);
    if (r)
        ExitProcess(25);
    VkInstance dispatch = instance;
#define VK(fn) ((PFN_vk##fn)get(dispatch, "vk" #fn))
#define CHECK(fn, ...)                                                                             \
    do {                                                                                           \
        r = VK(fn)(__VA_ARGS__);                                                                   \
        logcode("PROBE " #fn " ", r);                                                              \
        if (r)                                                                                     \
            ExitProcess(17);                                                                       \
    } while (0)
    VkPhysicalDeviceMemoryProperties mem;
    VK(GetPhysicalDeviceMemoryProperties)(list[0], &mem);
#ifndef TEST_BUFFER_MIB
#define TEST_BUFFER_MIB 32u
#endif
    const unsigned words = (TEST_BUFFER_MIB << 20) / sizeof(unsigned);
    VkBufferCreateInfo bi = {.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
                             .size = words * sizeof(unsigned),
                             .usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT};
#ifdef TEST_EXTERNAL_MEMORY
    VkPhysicalDeviceExternalBufferInfo search = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_BUFFER_INFO,
        .usage = bi.usage,
        .handleType = VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT};
    VkExternalBufferProperties out = {.sType = VK_STRUCTURE_TYPE_EXTERNAL_BUFFER_PROPERTIES};
    VK(GetPhysicalDeviceExternalBufferProperties)(list[0], &search, &out);
    logcode("PROBE external features ", out.externalMemoryProperties.externalMemoryFeatures);
    if ((out.externalMemoryProperties.externalMemoryFeatures & 6) != 6)
        ExitProcess(33);
    VkExternalMemoryBufferCreateInfo extbuf = {
        .sType = VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_BUFFER_CREATE_INFO,
        .handleTypes = search.handleType};
    bi.pNext = &extbuf;
#endif
    VkBuffer buf;
    CHECK(CreateBuffer, dev, &bi, NULL, &buf);
    VkMemoryRequirements req;
    VK(GetBufferMemoryRequirements)(dev, buf, &req);
    unsigned t;
    for (t = 0; t < mem.memoryTypeCount; ++t) {
        logcode("PROBE memflags ", mem.memoryTypes[t].propertyFlags);
        if ((req.memoryTypeBits & (1u << t)) && (mem.memoryTypes[t].propertyFlags & 6) == 6)
            break;
    }
    if (t == mem.memoryTypeCount)
        ExitProcess(18);
    VkMemoryAllocateInfo ai = {.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
                               .allocationSize = req.size,
                               .memoryTypeIndex = t};
#ifdef TEST_EXTERNAL_MEMORY
    VkExportMemoryAllocateInfo exp = {.sType = VK_STRUCTURE_TYPE_EXPORT_MEMORY_ALLOCATE_INFO,
                                      .handleTypes = search.handleType};
    VkMemoryDedicatedAllocateInfo dedicated = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO, .buffer = buf, .pNext = &exp};
    ai.pNext = &dedicated;
#endif
#ifdef TEST_HIGH_MAPPING
    // Keep eight 256 MiB allocations live so the GPU fill must address
    // memory beyond the first two GiB of the host-visible window.
    static VkDeviceMemory prefix[8];
    static volatile unsigned *edge[8];
    for (unsigned j = 0; j < 8; ++j) {
        void *base = NULL;
        CHECK(AllocateMemory, dev, &ai, NULL, &prefix[j]);
        CHECK(MapMemory, dev, prefix[j], 0, req.size, 0, &base);
        edge[j] = base;
        edge[j][0] = j + 1;
        edge[j][words - 1] = ~j;
    }
#endif
    VkDeviceMemory memory;
    CHECK(AllocateMemory, dev, &ai, NULL, &memory);
    CHECK(BindBufferMemory, dev, buf, memory, 0);
    void *ptr = NULL;
    CHECK(MapMemory, dev, memory, 0, req.size, 0, &ptr);
    for (unsigned j = 0; j < words; ++j)
        ((volatile unsigned *)ptr)[j] = 0x1234;
#ifdef TEST_EXTERNAL_MEMORY
    VkMemoryGetWin32HandleInfoKHR info = {.sType =
                                              VK_STRUCTURE_TYPE_MEMORY_GET_WIN32_HANDLE_INFO_KHR,
                                          .handleType = search.handleType,
                                          .memory = memory};
    HANDLE shared = NULL;
    CHECK(GetMemoryWin32HandleKHR, dev, &info, &shared);
    // Check handle type, exact size, duplicate ownership and revocation without
    // passing an invalid Vulkan object to the loader or touching a foreign context.
    unsigned (*lookup)(HANDLE, uint64_t, void **) =
        (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "WxeVenusImport");
    void *view = NULL;
    if (!lookup || lookup(GetCurrentProcess(), req.size, &view) ||
        lookup(shared, req.size + 1, &view) || !lookup(shared, req.size, &view) || view != ptr)
        ExitProcess(37);
    HANDLE dup = NULL;
    if (!DuplicateHandle(GetCurrentProcess(), shared, GetCurrentProcess(), &dup, 0, FALSE,
                         DUPLICATE_SAME_ACCESS))
        ExitProcess(35);
    if (!CloseHandle(shared))
        ExitProcess(36);
    if (lookup(shared, req.size, &view))
        ExitProcess(38);
    shared = dup;
    VkPhysicalDeviceExternalSemaphoreInfo si = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_SEMAPHORE_INFO,
        .handleType = VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_OPAQUE_WIN32_BIT};
    VkExternalSemaphoreProperties sp = {.sType = VK_STRUCTURE_TYPE_EXTERNAL_SEMAPHORE_PROPERTIES};
    VK(GetPhysicalDeviceExternalSemaphoreProperties)(list[0], &si, &sp);
    logcode("PROBE binary features ", sp.externalSemaphoreFeatures);
    if ((sp.externalSemaphoreFeatures & 3) != 3)
        ExitProcess(39);
    VkExportSemaphoreCreateInfo es = {.sType = VK_STRUCTURE_TYPE_EXPORT_SEMAPHORE_CREATE_INFO,
                                      .handleTypes = si.handleType};
    VkSemaphoreCreateInfo sc = {.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO, .pNext = &es};
    VkSemaphore a, b;
    CHECK(CreateSemaphore, dev, &sc, NULL, &a);
    VkSemaphoreGetWin32HandleInfoKHR gi = {
        .sType = VK_STRUCTURE_TYPE_SEMAPHORE_GET_WIN32_HANDLE_INFO_KHR,
        .semaphore = a,
        .handleType = si.handleType};
    HANDLE sem = NULL;
    CHECK(GetSemaphoreWin32HandleKHR, dev, &gi, &sem);
    HANDLE (*copy_sem)(HANDLE) =
        (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "WxeVenusSemaphore");
    HANDLE narrow = NULL;
    if (!copy_sem || copy_sem(shared) || WaitForSingleObject(sem, 0) != WAIT_TIMEOUT)
        ExitProcess(41);
    if (!DuplicateHandle(GetCurrentProcess(), sem, GetCurrentProcess(), &narrow, SYNCHRONIZE, FALSE,
                         0) ||
        copy_sem(narrow) || !CloseHandle(narrow))
        ExitProcess(42);
    VkQueue export_queue = q;
    VkDevice first = dev;
    VkDeviceMemory source_mem = memory;
    VkBuffer source_buffer = buf;
#ifdef TEST_MULTIPLE_INSTANCES
    VkInstance other = NULL;
    r = create(&ci, NULL, &other);
    logcode("PROBE second instance ", r);
    if (r || !other || other == instance)
        ExitProcess(64);
    VkPhysicalDevice second[8];
    count = ARRAYSIZE(second);
    r = ((PFN_vkEnumeratePhysicalDevices)get(other, "vkEnumeratePhysicalDevices"))(
        other, &count, second);
    logcode("PROBE second enumeration ", r);
    if (r || !count)
        ExitProcess(65);
    static VkPhysicalDeviceProperties found;
    ((PFN_vkGetPhysicalDeviceProperties)get(other, "vkGetPhysicalDeviceProperties"))(
        second[0], &found);
    if (found.vendorID != p.vendorID || found.deviceID != p.deviceID)
        ExitProcess(66);
    if (check_adapter(get, instance, list[0]) != check_adapter(get, other, second[0]))
        ExitProcess(78);
    logcode("PROBE matching DXGI adapters ", 1);
    dispatch = other;
    CHECK(CreateDevice, second[0], &dci, NULL, &dev);
#else
    CHECK(CreateDevice, list[0], &dci, NULL, &dev);
#endif
    VK(GetDeviceQueue)(dev, i, 0, &q);
    sc.pNext = NULL;
    CHECK(CreateSemaphore, dev, &sc, NULL, &b);
    VkImportSemaphoreWin32HandleInfoKHR is = {
        .sType = VK_STRUCTURE_TYPE_IMPORT_SEMAPHORE_WIN32_HANDLE_INFO_KHR,
        .semaphore = b,
        .handleType = si.handleType,
        .handle = sem};
    CHECK(ImportSemaphoreWin32HandleKHR, dev, &is);
    if (!CloseHandle(sem))
        ExitProcess(40);
    VkInstance receiving = dispatch;
    dispatch = instance;
    VkSubmitInfo first_signal = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO, .signalSemaphoreCount = 1, .pSignalSemaphores = &a};
    CHECK(QueueSubmit, export_queue, 1, &first_signal, VK_NULL_HANDLE);
    dispatch = receiving;
    VkPipelineStageFlags stage = VK_PIPELINE_STAGE_ALL_COMMANDS_BIT;
    VkSubmitInfo receiver = {.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
                             .waitSemaphoreCount = 1,
                             .pWaitSemaphores = &b,
                             .pWaitDstStageMask = &stage};
    CHECK(QueueSubmit, q, 1, &receiver, VK_NULL_HANDLE);
    CHECK(CreateBuffer, dev, &bi, NULL, &buf);
    VkImportMemoryWin32HandleInfoKHR imp = {
        .sType = VK_STRUCTURE_TYPE_IMPORT_MEMORY_WIN32_HANDLE_INFO_KHR,
        .handleType = search.handleType,
        .handle = shared};
    dedicated.buffer = buf;
    dedicated.pNext = &imp;
    CHECK(AllocateMemory, dev, &ai, NULL, &memory);
    if (!CloseHandle(shared))
        ExitProcess(34);
    CHECK(BindBufferMemory, dev, buf, memory, 0);
#endif
    VkCommandPoolCreateInfo poolinfo = {.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
                                        .queueFamilyIndex = i};
    VkCommandPool pool;
    CHECK(CreateCommandPool, dev, &poolinfo, NULL, &pool);
    VkCommandBufferAllocateInfo alloc = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
                                         .commandPool = pool,
                                         .commandBufferCount = 1};
    VkCommandBuffer cb;
    CHECK(AllocateCommandBuffers, dev, &alloc, &cb);
    VkCommandBufferBeginInfo begin = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
#ifdef TEST_COMMAND_REUSE
    // Each recording consumes at least 16 KiB in Venus command stream
    // storage. The total exceeds the aperture even with no in-flight work.
    PFN_vkBeginCommandBuffer start_cmd = VK(BeginCommandBuffer);
    PFN_vkEndCommandBuffer finish_cmd = VK(EndCommandBuffer);
    PFN_vkResetCommandPool reset_cmd = VK(ResetCommandPool);
    if (!start_cmd || !finish_cmd || !reset_cmd) ExitProcess(61);
    for (unsigned j = 0; j < 32768; ++j) {
        r = start_cmd(cb, &begin);
        if (!r) r = finish_cmd(cb);
        if (!r) r = reset_cmd(dev, pool, 0);
        if (r) {
            logcode("PROBE recording failed at ", j);
            logcode("PROBE result ", r);
            ExitProcess(62);
        }
    }
    logcode("PROBE successful recordings ", 32768);
#endif
    CHECK(BeginCommandBuffer, cb, &begin);
    VK(CmdFillBuffer)(cb, buf, 0, bi.size, 0x56ca002a);
    VkMemoryBarrier mb = {.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER,
                          .srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
                          .dstAccessMask = VK_ACCESS_HOST_READ_BIT};
    VK(CmdPipelineBarrier)(cb, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 1,
                           &mb, 0, NULL, 0, NULL);
    CHECK(EndCommandBuffer, cb);
    VkSubmitInfo sub = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &cb};
#ifdef TEST_EXTERNAL_MEMORY
    sub.signalSemaphoreCount = 1;
    sub.pSignalSemaphores = &b;
#endif
    CHECK(QueueSubmit, q, 1, &sub, VK_NULL_HANDLE);
#ifdef TEST_EXTERNAL_MEMORY
    dispatch = instance;
    receiver.pWaitSemaphores = &a;
    CHECK(QueueSubmit, export_queue, 1, &receiver, VK_NULL_HANDLE);
    CHECK(QueueWaitIdle, export_queue);
    dispatch = receiving;
    logcode("PROBE two-way sync ", 1);
#endif
    CHECK(QueueWaitIdle, q);
    for (unsigned j = 0; j < words; ++j)
        if (((volatile unsigned *)ptr)[j] != 0x56ca002a)
            ExitProcess(19);
    logcode("PROBE verified ", words);
#ifdef TEST_HIGH_MAPPING
    for (unsigned j = 0; j < 8; ++j) {
        if (edge[j][0] != j + 1 || edge[j][words - 1] != ~j)
            ExitProcess(60);
        VK(UnmapMemory)(dev, prefix[j]);
        VK(FreeMemory)(dev, prefix[j], NULL);
    }
    logcode("PROBE prefix intact ", 8);
#endif
#ifdef TEST_EXTERNAL_MEMORY
    VK(DestroyCommandPool)(dev, pool, NULL);
    VK(DestroyBuffer)(dev, buf, NULL);
    VK(FreeMemory)(dev, memory, NULL);
    VK(DestroySemaphore)(dev, b, NULL);
    VK(DestroyDevice)(dev, NULL);
    dispatch = instance;
    VK(DestroySemaphore)(first, a, NULL);
#ifdef TEST_MULTIPLE_INSTANCES
    ((PFN_vkDestroyInstance)get(other, "vkDestroyInstance"))(other, NULL);
    CHECK(QueueWaitIdle, export_queue);
#endif
    VK(UnmapMemory)(first, source_mem);
    VK(DestroyBuffer)(first, source_buffer, NULL);
    VK(FreeMemory)(first, source_mem, NULL);
    VK(DestroyDevice)(first, NULL);
#else
    HINSTANCE mod = GetModuleHandleW(NULL);
    WNDCLASSW cls = {
        .lpfnWndProc = DefWindowProcW, .hInstance = mod, .lpszClassName = L"VulkanWindow"};
    if (!RegisterClassW(&cls))
        ExitProcess(21);
    HWND hwnd = CreateWindowExW(0, cls.lpszClassName, L"Vulkan | GPU presentation test",
                                WS_VISIBLE | WS_OVERLAPPEDWINDOW, 200, 120, 524, 360, NULL, NULL,
                                mod, NULL);
    if (!hwnd)
        ExitProcess(22);
    ShowWindow(hwnd, SW_SHOW);
    VkSurfaceKHR surface;
    VkWin32SurfaceCreateInfoKHR sci = {
        .sType = VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR, .hinstance = mod, .hwnd = hwnd};
    CHECK(CreateWin32SurfaceKHR, instance, &sci, NULL, &surface);
    VkBool32 support;
    CHECK(GetPhysicalDeviceSurfaceSupportKHR, list[0], i, surface, &support);
    if (!support)
        ExitProcess(23);
    VkSurfaceCapabilitiesKHR caps;
    CHECK(GetPhysicalDeviceSurfaceCapabilitiesKHR, list[0], surface, &caps);
    VkSurfaceFormatKHR formats[16];
    n = 16;
    CHECK(GetPhysicalDeviceSurfaceFormatsKHR, list[0], surface, &n, formats);
    if (!n || !(caps.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_DST_BIT))
        ExitProcess(24);
    logcode("PROBE surface width ", caps.currentExtent.width);
    logcode("PROBE surface height ", caps.currentExtent.height);
    VkSwapchainCreateInfoKHR si = {.sType = VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR,
                                   .surface = surface,
                                   .minImageCount = caps.minImageCount,
                                   .imageFormat = formats[0].format,
                                   .imageColorSpace = formats[0].colorSpace,
                                   .imageExtent = caps.currentExtent,
                                   .imageArrayLayers = 1,
                                   .imageUsage = VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                                   .preTransform = caps.currentTransform,
                                   .compositeAlpha = VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR,
                                   .presentMode = VK_PRESENT_MODE_FIFO_KHR,
                                   .clipped = VK_TRUE};
    VkSwapchainKHR swap;
    CHECK(CreateSwapchainKHR, dev, &si, NULL, &swap);
    VkImage images[8];
    n = 8;
    CHECK(GetSwapchainImagesKHR, dev, swap, &n, images);
    VkSemaphoreCreateInfo smi = {.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    VkSemaphore available, ready;
    CHECK(CreateSemaphore, dev, &smi, NULL, &available);
    CHECK(CreateSemaphore, dev, &smi, NULL, &ready);
    // Alternate two sRGB clears for independently captured desktop images.
    for (unsigned frame = 0; frame < 8; frame++) {
        unsigned index = 0;
        CHECK(AcquireNextImageKHR, dev, swap, UINT64_MAX, available, VK_NULL_HANDLE, &index);
        CHECK(ResetCommandPool, dev, pool, 0);
        CHECK(BeginCommandBuffer, cb, &begin);
        VkImageMemoryBarrier img = {.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                                    .dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT,
                                    .oldLayout = VK_IMAGE_LAYOUT_UNDEFINED,
                                    .newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                    .srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
                                    .dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED,
                                    .image = images[index],
                                    .subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
        VK(CmdPipelineBarrier)(cb, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                               VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, NULL, 0, NULL, 1, &img);
        VkClearColorValue color = {
            {frame % 2 ? 0.03f : 0.91f, 0.3f, frame % 2 ? 0.82f : 0.02f, 1.0f}};
        VK(CmdClearColorImage)(cb, images[index], VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, &color, 1,
                               &img.subresourceRange);
        img.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        img.dstAccessMask = 0;
        img.oldLayout = img.newLayout;
        img.newLayout = VK_IMAGE_LAYOUT_PRESENT_SRC_KHR;
        VK(CmdPipelineBarrier)(cb, VK_PIPELINE_STAGE_TRANSFER_BIT,
                               VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, 0, 0, NULL, 0, NULL, 1, &img);
        CHECK(EndCommandBuffer, cb);
        VkPipelineStageFlags stage = VK_PIPELINE_STAGE_TRANSFER_BIT;
        sub.waitSemaphoreCount = 1;
        sub.pWaitSemaphores = &available;
        sub.pWaitDstStageMask = &stage;
        sub.signalSemaphoreCount = 1;
        sub.pSignalSemaphores = &ready;
        CHECK(QueueSubmit, q, 1, &sub, VK_NULL_HANDLE);
        VkPresentInfoKHR present = {.sType = VK_STRUCTURE_TYPE_PRESENT_INFO_KHR,
                                    .waitSemaphoreCount = 1,
                                    .pWaitSemaphores = &ready,
                                    .swapchainCount = 1,
                                    .pSwapchains = &swap,
                                    .pImageIndices = &index};
        CHECK(QueuePresentKHR, q, &present);
        CHECK(QueueWaitIdle, q);
        for (unsigned k = 0; k < 200; k++) {
            MSG msg;
            while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE))
                DispatchMessageW(&msg);
            Sleep(10);
        }
    }
    VK(DestroySemaphore)(dev, available, NULL);
    VK(DestroySemaphore)(dev, ready, NULL);
    VK(DestroySwapchainKHR)(dev, swap, NULL);
    VK(DestroySurfaceKHR)(instance, surface, NULL);
    DestroyWindow(hwnd);
    VK(DestroyCommandPool)(dev, pool, NULL);
    VK(UnmapMemory)(dev, memory);
    VK(DestroyBuffer)(dev, buf, NULL);
    VK(FreeMemory)(dev, memory, NULL);
    ((PFN_vkDestroyDevice)get(instance, "vkDestroyDevice"))(dev, NULL);
#endif
    ((PFN_vkDestroyInstance)get(instance, "vkDestroyInstance"))(instance, NULL);
    ExitProcess(0);
}
