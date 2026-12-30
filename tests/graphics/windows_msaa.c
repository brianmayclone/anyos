// SPDX-License-Identifier: MIT
// Query RGBA8, or append "formats" to include HDR and depth targets.
// D3D "patterns" logs the boundary between indices and reserved selectors.
// D3D "quality" probes zero and the first out-of-range quality index.
// Vulkan "locations" also reports the programmable sample location limits.
// D3D "counts" also attempts counts with zero quality levels.
// D3D12 "typeless" uses typed depth quality levels for typeless allocations.
// D3D12 "layouts" compares copy footprints with advertised counts.
// D3D12 "sizes" queries allocation requirements without creating resources.
// Use a fresh process per API. PE32 uses Venus or D3D11.
#define COBJMACROS
#define INITGUID
#define WIDL_C_INLINE_WRAPPERS
#define VK_NO_PROTOTYPES
#include <windows.h>
#include <d3d11.h>
#include <d3d12.h>
#include <vulkan/vulkan.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Write a complete result at once, even with verbose syscall logging.
static int report(const char *format, ...) {
    char text[512];
    va_list args;
    va_start(args, format);
    int n = vsnprintf(text, sizeof text, format, args);
    va_end(args);
    DWORD written;
    return n > 0 && (size_t)n < sizeof text &&
        WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), text, n, &written, NULL) && written == (DWORD)n;
}

#define CHECK(x) do { if (!(x)) { report("MSAA failure line %d\n", __LINE__); return 1; } } while (0)
#define LOAD(name) PFN_##name name = (PFN_##name)get(instance, #name); CHECK(name)

struct target {
    const char *name;
    DXGI_FORMAT dxgi;
    VkFormat vk;
    int depth;
};

static const struct target targets[] = {
    {"RGBA8", DXGI_FORMAT_R8G8B8A8_UNORM, VK_FORMAT_R8G8B8A8_UNORM, 0},
    {"RGBA16F", DXGI_FORMAT_R16G16B16A16_FLOAT, VK_FORMAT_R16G16B16A16_SFLOAT, 0},
    {"R11G11B10F", DXGI_FORMAT_R11G11B10_FLOAT, VK_FORMAT_B10G11R11_UFLOAT_PACK32, 0},
    {"D32F", DXGI_FORMAT_D32_FLOAT, VK_FORMAT_D32_SFLOAT, 1},
    {"D24S8", DXGI_FORMAT_D24_UNORM_S8_UINT, VK_FORMAT_D24_UNORM_S8_UINT, 1}
};

static int sample_locations(PFN_vkGetInstanceProcAddr get, VkInstance instance,
                            VkPhysicalDevice gpu, const VkPhysicalDeviceProperties *props) {
    LOAD(vkEnumerateDeviceExtensionProperties);
    uint32_t count = 0;
    CHECK(vkEnumerateDeviceExtensionProperties(gpu, NULL, &count, NULL) == VK_SUCCESS);
    VkExtensionProperties *extensions = calloc(count ? count : 1, sizeof *extensions);
    CHECK(extensions);
    VkResult result = vkEnumerateDeviceExtensionProperties(gpu, NULL, &count, extensions);
    int present = 0;
    if (result == VK_SUCCESS) {
        for (uint32_t i = 0; i < count; ++i)
            if (!strcmp(extensions[i].extensionName, VK_EXT_SAMPLE_LOCATIONS_EXTENSION_NAME)) present = 1;
    }
    free(extensions);
    CHECK(result == VK_SUCCESS);
    CHECK(report("MSAA Vulkan standard=%u extensions=%u VK_EXT_sample_locations=%d\n",
                 props->limits.standardSampleLocations, count, present));
    if (present) {
        LOAD(vkGetPhysicalDeviceProperties2);
        LOAD(vkGetPhysicalDeviceMultisamplePropertiesEXT);
        VkPhysicalDeviceSampleLocationsPropertiesEXT locations = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLE_LOCATIONS_PROPERTIES_EXT};
        VkPhysicalDeviceProperties2 properties = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2, .pNext = &locations};
        vkGetPhysicalDeviceProperties2(gpu, &properties);
        VkMultisamplePropertiesEXT grid = {.sType = VK_STRUCTURE_TYPE_MULTISAMPLE_PROPERTIES_EXT};
        vkGetPhysicalDeviceMultisamplePropertiesEXT(gpu, VK_SAMPLE_COUNT_4_BIT, &grid);
        CHECK(report("MSAA Vulkan locations mask=%x grid4=%ux%u bits=%u variable=%u\n",
                     locations.sampleLocationSampleCounts, grid.maxSampleLocationGridSize.width,
                     grid.maxSampleLocationGridSize.height, locations.sampleLocationSubPixelBits,
                     locations.variableSampleLocations));
    }
    return 0;
}

static int vulkan(const WCHAR *path, unsigned formats, int locations) {
    HMODULE dll = LoadLibraryW(path ? path : L"vulkan-1.dll");
    CHECK(dll);
    PFN_vkGetInstanceProcAddr get = (void *)GetProcAddress(dll, path ? "vk_icdGetInstanceProcAddr" : "vkGetInstanceProcAddr");
    CHECK(get);
    PFN_vkCreateInstance create = (PFN_vkCreateInstance)get(NULL, "vkCreateInstance");
    CHECK(create);
    if (!path) {
        CHECK(!get(NULL, "vk_icdGetInstanceProcAddr"));
        CHECK(!get(NULL, "vkMissingCommand"));
        PFN_vkEnumerateInstanceExtensionProperties extensions =
            (PFN_vkEnumerateInstanceExtensionProperties)get(NULL, "vkEnumerateInstanceExtensionProperties");
        PFN_vkEnumerateInstanceLayerProperties layers =
            (void *)GetProcAddress(dll, "vkEnumerateInstanceLayerProperties");
        uint32_t n = 0, m = 0;
        CHECK(extensions && extensions(NULL, &n, NULL) == VK_SUCCESS);
        CHECK(layers && layers(&m, NULL) == VK_SUCCESS);
        CHECK(report("MSAA loader extensions=%u layers=%u\n", n, m));
    }
    VkInstance instance;
    VkInstanceCreateInfo info = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    VkApplicationInfo app = {.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1};
    if (locations) info.pApplicationInfo = &app;
    if (!path) {
        const char *missing = "VK_LAYER_missing_test_layer";
        VkInstanceCreateInfo invalid = info;
        invalid.enabledLayerCount = 1;
        invalid.ppEnabledLayerNames = &missing;
        CHECK(create(&invalid, NULL, &instance) == VK_ERROR_LAYER_NOT_PRESENT);
    }
    CHECK(create(&info, NULL, &instance) == VK_SUCCESS);
    LOAD(vkEnumeratePhysicalDevices);
    LOAD(vkGetPhysicalDeviceProperties);
    LOAD(vkGetPhysicalDeviceImageFormatProperties);
    LOAD(vkDestroyInstance);
    VkPhysicalDevice gpu;
    uint32_t count = 1;
    CHECK(vkEnumeratePhysicalDevices(instance, &count, &gpu) == VK_SUCCESS && count == 1);
    VkPhysicalDeviceProperties props;
    vkGetPhysicalDeviceProperties(gpu, &props);
    if (!path) {
        PFN_vkGetPhysicalDeviceProperties direct = (void *)GetProcAddress(dll, "vkGetPhysicalDeviceProperties");
        VkPhysicalDeviceProperties other = {0};
        CHECK(direct);
        direct(gpu, &other);
        CHECK(props.deviceName[0] && !strcmp(other.deviceName, props.deviceName));
        CHECK(props.apiVersion && props.apiVersion == other.apiVersion);
    }
    if (locations) CHECK(!sample_locations(get, instance, gpu, &props));
    for (unsigned i = 0; i < formats; i++) {
        const struct target *t = &targets[i];
        VkImageFormatProperties image;
        VkImageUsageFlags use = t->depth ? VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT : VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
        VkResult result = vkGetPhysicalDeviceImageFormatProperties(gpu, t->vk,
            VK_IMAGE_TYPE_2D, VK_IMAGE_TILING_OPTIMAL, use, 0, &image);
        if (result == VK_ERROR_FORMAT_NOT_SUPPORTED && i) {
            CHECK(report("MSAA Vulkan %s unsupported\n", t->name));
            continue;
        }
        CHECK(result == VK_SUCCESS);
        VkSampleCountFlags limit = t->depth ? props.limits.framebufferDepthSampleCounts
                                            : props.limits.framebufferColorSampleCounts;
        if (t->vk == VK_FORMAT_D24_UNORM_S8_UINT) limit &= props.limits.framebufferStencilSampleCounts;
        CHECK(report("MSAA Vulkan %s mask=%x %s=%x device=%s\n", t->name, image.sampleCounts,
                     t->depth ? "depth" : "color", limit, props.deviceName));
        CHECK(image.sampleCounts & VK_SAMPLE_COUNT_1_BIT);
    }
    vkDestroyInstance(instance, NULL);
    return 0;
}

static D3D12_RESOURCE_DESC target_desc(const struct target *t, UINT samples, UINT side) {
    return (D3D12_RESOURCE_DESC){.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        .Width = side, .Height = side, .DepthOrArraySize = 1, .MipLevels = 1,
        .Format = t->dxgi, .SampleDesc = {samples, 0},
        .Flags = t->depth ? D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL : D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET};
}

// Query all planes together. A nonzero base distinguishes offsets from total bytes.
static int layouts(ID3D12Device *device, const struct target *t, const UINT levels[3]) {
    const UINT planes = t->dxgi == DXGI_FORMAT_D24_UNORM_S8_UINT ? 2 : 1;
    int mismatch = 0;
    for (UINT i = 0; i < 3; ++i) {
        D3D12_RESOURCE_DESC desc = target_desc(t, 1u << i, 65);
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT layout[2] = {0};
        UINT rows[2] = {0};
        UINT64 bytes[2] = {0}, total = 0;
        ID3D12Device_GetCopyableFootprints(device, &desc, 0, planes, 512,
                                           layout, rows, bytes, &total);
        if ((total != UINT64_MAX) != (levels[i] != 0)) mismatch = 1;
        UINT64 end = 0;
        for (UINT j = 0; j < planes; ++j) {
            const D3D12_SUBRESOURCE_FOOTPRINT *f = &layout[j].Footprint;
            CHECK(report("MSAA layout %s x%u plane=%u offset=%llu rows=%u bytes=%llu pitch=%u total=%llu\n",
                         t->name, 1u << i, j, layout[j].Offset, rows[j], bytes[j], f->RowPitch, total));
            if (total == UINT64_MAX) continue;
            CHECK(f->Width == 65 && f->Height == 65 && f->Depth == 1 && rows[j] == 65);
            CHECK(bytes[j] && bytes[j] <= f->RowPitch && !(f->RowPitch % 256));
            CHECK(layout[j].Offset == 512 + ((end + 511) & ~(UINT64)511));
            end = layout[j].Offset - 512 + 64ull * f->RowPitch + bytes[j];
        }
        if (total != UINT64_MAX) CHECK(total == end);
    }
    return mismatch;
}

// Large targets make differences visible even with 4 MiB MSAA alignment.
static int sizes(ID3D12Device *device, const struct target *t, const UINT levels[3]) {
    const UINT sides[] = {64, 2048};
    for (unsigned j = 0; j < ARRAYSIZE(sides); ++j) {
        for (UINT i = 0; i < 3; ++i) {
            D3D12_RESOURCE_DESC desc = target_desc(t, 1u << i, sides[j]);
            D3D12_RESOURCE_ALLOCATION_INFO info = ID3D12Device_GetResourceAllocationInfo(device, 0, 1, &desc);
            CHECK(report("MSAA size %s side=%u x%u bytes=%llu align=%llu\n",
                         t->name, sides[j], 1u << i, info.SizeInBytes, info.Alignment));
            if (info.SizeInBytes == ~(UINT64)0) {
                CHECK(!levels[i]);
                continue;
            }
            CHECK(info.SizeInBytes && info.Alignment && !(info.Alignment & (info.Alignment - 1)));
        }
    }
    return 0;
}

// Keep the API result separate from the sample count reported by the resource.
static HRESULT allocate(ID3D11Device *d11, ID3D12Device *d12, const struct target *t, DXGI_SAMPLE_DESC request, DXGI_SAMPLE_DESC *actual) {
    *actual = (DXGI_SAMPLE_DESC){0};
    HRESULT hr;
    if (d11) {
        D3D11_TEXTURE2D_DESC desc = {.Width = 64, .Height = 64, .MipLevels = 1, .ArraySize = 1,
            .Format = t->dxgi, .SampleDesc = request,
            .BindFlags = t->depth ? D3D11_BIND_DEPTH_STENCIL : D3D11_BIND_RENDER_TARGET};
        ID3D11Texture2D *image = NULL;
        hr = ID3D11Device_CreateTexture2D(d11, &desc, NULL, &image);
        if (FAILED(hr)) return hr;
        if (!image) return hr;
        D3D11_TEXTURE2D_DESC returned = {0};
        ID3D11Texture2D_GetDesc(image, &returned);
        *actual = returned.SampleDesc;
        ID3D11Texture2D_Release(image);
    } else {
        D3D12_HEAP_PROPERTIES heap = {.Type = D3D12_HEAP_TYPE_DEFAULT};
        D3D12_RESOURCE_DESC desc = target_desc(t, request.Count, 64);
        desc.SampleDesc = request;
        ID3D12Resource *image = NULL;
        hr = ID3D12Device_CreateCommittedResource(d12, &heap, 0, &desc,
            t->depth ? D3D12_RESOURCE_STATE_DEPTH_WRITE : D3D12_RESOURCE_STATE_RENDER_TARGET,
            NULL, &IID_ID3D12Resource, (void **)&image);
        if (FAILED(hr)) return hr;
        if (!image) return hr;
        *actual = ID3D12Resource_GetDesc(image).SampleDesc;
        ID3D12Resource_Release(image);
    }
    return hr;
}

enum mode { QUERY, FORMATS, COUNTS, SIZES, TYPELESS, LAYOUTS, QUALITY, PATTERNS, LOCATIONS };

static int direct3d(int version, enum mode mode) {
    unsigned formats = mode == QUERY ? 1 : ARRAYSIZE(targets);
    unsigned pattern_pairs = 0;
    int mismatch = 0;
    ID3D11Device *d11 = NULL;
    ID3D12Device *d12 = NULL;
    HMODULE dll = LoadLibraryA(version == 11 ? "d3d11.dll" : "d3d12.dll");
    CHECK(dll);
    if (version == 11) {
        PFN_D3D11_CREATE_DEVICE create = (void *)GetProcAddress(dll, "D3D11CreateDevice");
        CHECK(create && SUCCEEDED(create(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0,
            NULL, 0, D3D11_SDK_VERSION, &d11, NULL, NULL)) && d11);
    } else {
        PFN_D3D12_CREATE_DEVICE create = (void *)GetProcAddress(dll, "D3D12CreateDevice");
        CHECK(create && SUCCEEDED(create(NULL, D3D_FEATURE_LEVEL_11_0,
            &IID_ID3D12Device, (void **)&d12)) && d12);
    }
    for (unsigned j = 0; j < formats; j++) {
        const struct target *t = &targets[j];
        const DXGI_FORMAT format = t->dxgi;
        struct target resource;
        if (mode == TYPELESS) {
            if (!t->depth) continue;
            resource = *t;
            if (format == DXGI_FORMAT_D32_FLOAT) {
                resource.dxgi = DXGI_FORMAT_R32_TYPELESS;
                resource.name = "R32_TYPELESS";
            } else {
                CHECK(format == DXGI_FORMAT_D24_UNORM_S8_UINT);
                resource.dxgi = DXGI_FORMAT_R24G8_TYPELESS;
                resource.name = "R24G8_TYPELESS";
            }
            t = &resource;
        }
        UINT levels[3] = {0};
        for (UINT i = 0; i < 3; ++i) {
            if (d11) {
                CHECK(SUCCEEDED(ID3D11Device_CheckMultisampleQualityLevels(d11, format, 1u << i, &levels[i])));
            } else {
                D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS q = {.Format = format, .SampleCount = 1u << i};
                CHECK(SUCCEEDED(ID3D12Device_CheckFeatureSupport(d12,
                    D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS, &q, sizeof q)));
                levels[i] = q.NumQualityLevels;
            }
        }
        CHECK(report("MSAA D3D%d %s x1=%u x2=%u x4=%u\n", version, t->name, levels[0], levels[1], levels[2]));
        CHECK(levels[0]);
        if (mode == QUERY) continue;
        if (mode == LAYOUTS) {
            mismatch |= layouts(d12, t, levels);
            continue;
        }
        if (mode == SIZES || mode == TYPELESS) {
            CHECK(d12 && !sizes(d12, t, levels));
            if (mode == SIZES) continue;
        }
        const int all_counts = mode == COUNTS || mode == TYPELESS;
        UINT created = 0;
        for (UINT i = 0; i < 3; i++) {
            if (!all_counts && !levels[i]) continue;
            UINT samples = 1u << i;
            DXGI_SAMPLE_DESC request = {samples, 0}, returned;
            if (mode == PATTERNS) {
                if (samples == 1) continue;
                const UINT values[] = {0xfffffffdu, 0xfffffffeu, 0xffffffffu};
                for (unsigned k = 0; k < ARRAYSIZE(values); ++k) {
                    request.Quality = values[k];
                    HRESULT result = allocate(d11, d12, t, request, &returned);
                    CHECK(report("MSAA pattern %s x%u q=%08x hr=%08lx got=%u/%08x\n",
                                 t->name, samples, request.Quality, (DWORD)result,
                                 returned.Count, returned.Quality));
                    // Reserved selectors are observational. Only test the ordinary index.
                    if (k == 0 && result != E_INVALIDARG && result != DXGI_ERROR_UNSUPPORTED)
                        mismatch = 1;
                }
                ++pattern_pairs;
                continue;
            }
            HRESULT hr = allocate(d11, d12, t, request, &returned);
            UINT actual = returned.Count;
            if (mode == QUALITY) {
                CHECK(report("MSAA D3D%d %s x%u q=0 hr=%08lx got=%u/%u\n",
                             version, t->name, samples, (DWORD)hr, actual, returned.Quality));
                if (FAILED(hr) || actual != samples || returned.Quality) mismatch = 1;
                // Two reserved pattern selectors are not ordinary quality indices.
                CHECK(levels[i] < 0xfffffffeu);
                request.Quality = levels[i];
                hr = allocate(d11, d12, t, request, &returned);
                CHECK(report("MSAA D3D%d %s x%u q=%u hr=%08lx got=%u/%u\n",
                             version, t->name, samples, request.Quality, (DWORD)hr,
                             returned.Count, returned.Quality));
                if (hr != E_INVALIDARG && hr != DXGI_ERROR_UNSUPPORTED) mismatch = 1;
                continue;
            }
            // In counts mode also request unadvertised counts. Finish the matrix
            // even if an allocation disagrees with the device's query result.
            int bad = levels[i] ? FAILED(hr) || actual != samples
                                : (hr != E_INVALIDARG && hr != DXGI_ERROR_UNSUPPORTED);
            if (all_counts || bad)
                CHECK(report("MSAA D3D%d %s x%u hr=%08lx actual=%u\n",
                             version, t->name, samples, (DWORD)hr, actual));
            if (bad) mismatch = 1;
            if (SUCCEEDED(hr) && actual == samples) created |= samples;
        }
        if (mode == QUALITY || mode == PATTERNS) continue;
        CHECK(report("MSAA D3D%d %s created=%x\n", version, t->name, created));
    }
    if (d11) ID3D11Device_Release(d11);
    if (d12) ID3D12Device_Release(d12);
    if (mode == PATTERNS) {
        CHECK(report("MSAA D3D%d pattern_pairs=%u\n", version, pattern_pairs));
        if (!pattern_pairs) return 77;
    }
    return mismatch;
}

int main(int argc, char **argv) {
    if (argc < 2 || argc > 3) return 22;
    enum mode mode = QUERY;
    if (argc == 3) {
        if (!strcmp(argv[2], "formats")) mode = FORMATS;
        else if (!strcmp(argv[2], "locations")) mode = LOCATIONS;
        else if (!strcmp(argv[2], "patterns")) mode = PATTERNS;
        else if (!strcmp(argv[2], "quality")) mode = QUALITY;
        else if (!strcmp(argv[2], "counts")) mode = COUNTS;
        else if (!strcmp(argv[2], "typeless")) mode = TYPELESS;
        else if (!strcmp(argv[2], "layouts")) mode = LAYOUTS;
        else if (!strcmp(argv[2], "sizes")) mode = SIZES;
        else return 22;
    }
#ifdef _WIN64
    if (mode != LOCATIONS && !strcmp(argv[1], "12")) return direct3d(12, mode);
#endif
    if (mode == SIZES || mode == TYPELESS || mode == LAYOUTS) return 22;
    if (mode != LOCATIONS && !strcmp(argv[1], "11")) return direct3d(11, mode);
    if (mode == COUNTS || mode == QUALITY || mode == PATTERNS) return 22;
    unsigned formats = mode == QUERY ? 1 : ARRAYSIZE(targets);
    if (!strcmp(argv[1], "loader")) return vulkan(NULL, formats, mode == LOCATIONS);
#ifdef _WIN64
    if (!strcmp(argv[1], "cpu")) return vulkan(L"C:\\Windows\\System32\\wxe-vulkan.dll", formats, mode == LOCATIONS);
    if (!strcmp(argv[1], "card")) return vulkan(L"C:\\Windows\\System32\\wxe-vulkan-card.dll", formats, mode == LOCATIONS);
#else
    if (!strcmp(argv[1], "venus")) return vulkan(L"C:\\Windows\\SysWOW64\\wxe-vulkan.dll", formats, mode == LOCATIONS);
#endif
    return 22;
}
