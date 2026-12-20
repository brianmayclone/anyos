// SPDX-License-Identifier: MIT
// The two devices share a renderer, but own distinct Vulkan memory objects.
static VkResult wxe_import_allocation(struct vn_device *dev, struct vn_device_memory *mem,
                                      const VkMemoryAllocateInfo *alloc,
                                      const VkImportMemoryWin32HandleInfoKHR *win) {
    if (win->handleType != VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT || !win->handle ||
        win->name)
        return VK_ERROR_INVALID_EXTERNAL_HANDLE;
    unsigned (*lookup)(HANDLE, uint64_t, void **) =
        (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "WxeVenusImport");
    struct vn_renderer_bo *bo = calloc(1, sizeof(*bo));
    if (!bo)
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    bo->mmap_size = alloc->allocationSize;
    bo->refcount = VN_REFCOUNT_INIT(1);
    bo->res_id = lookup ? lookup(win->handle, bo->mmap_size, &bo->mmap_ptr) : 0;
    if (!bo->res_id) {
        free(bo);
        return VK_ERROR_INVALID_EXTERNAL_HANDLE;
    }
    vn_ring_roundtrip(dev->primary_ring);
    struct vn_device_memory_alloc_info fixed;
    VkMemoryAllocateInfo copy = *vn_device_memory_fix_alloc_info(
        alloc, dev->physical_device->external_memory.renderer_handle_type, false, &fixed);
    const VkImportMemoryResourceInfoMESA import = {
        .sType = VK_STRUCTURE_TYPE_IMPORT_MEMORY_RESOURCE_INFO_MESA,
        .pNext = copy.pNext,
        .resourceId = bo->res_id,
    };
    copy.pNext = &import;
    VkResult result = vn_device_memory_alloc_simple(dev, mem, &copy);
    if (result != VK_SUCCESS) {
        free(bo);
        return result;
    }
    if (mem->base.base.export_handle_types) {
        HANDLE self = GetCurrentProcess();
        if (!DuplicateHandle(self, win->handle, self, &bo->shared, 0, FALSE,
                             DUPLICATE_SAME_ACCESS)) {
            vn_device_memory_free_simple(dev, mem);
            free(bo);
            return VK_ERROR_TOO_MANY_OBJECTS;
        }
    }
    mem->base_bo = bo;
    return VK_SUCCESS;
}
VkResult vn_GetMemoryWin32HandleKHR(VkDevice device, const VkMemoryGetWin32HandleInfoKHR *info,
                                    HANDLE *out) {
    struct vn_device_memory *mem = vn_device_memory_from_handle(info->memory);
    if (info->handleType != VK_EXTERNAL_MEMORY_HANDLE_TYPE_OPAQUE_WIN32_BIT || !mem ||
        !mem->base_bo || !mem->base_bo->shared)
        return VK_ERROR_INVALID_EXTERNAL_HANDLE;
    HANDLE self = GetCurrentProcess();
    return DuplicateHandle(self, mem->base_bo->shared, self, out, 0, FALSE, DUPLICATE_SAME_ACCESS)
               ? VK_SUCCESS
               : VK_ERROR_TOO_MANY_OBJECTS;
}
VkResult vn_GetMemoryWin32HandlePropertiesKHR(VkDevice device,
                                              VkExternalMemoryHandleTypeFlagBits type,
                                              HANDLE handle,
                                              VkMemoryWin32HandlePropertiesKHR *props) {
    // This provider supports only OPAQUE_WIN32. Vulkan excludes opaque
    // handles from the memory-type query and requires the original type.
    return VK_ERROR_INVALID_EXTERNAL_HANDLE;
}
