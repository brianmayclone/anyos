// SPDX-License-Identifier: MIT
// A Win32 binary payload belongs to the kernel and may outlive either
// VkSemaphore. Imported handles are duplicated, never consumed on import.
static HANDLE wxe_payload(const struct vn_semaphore *sem) {
    return sem->win_temporary ? sem->win_temporary : sem->win_permanent;
}

static HANDLE wxe_duplicate(HANDLE handle) {
    HANDLE (*duplicate)(HANDLE) =
        (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "WxeVenusSemaphore");
    return duplicate ? duplicate(handle) : NULL;
}

VkResult vn_GetSemaphoreWin32HandleKHR(VkDevice device,
                                       const VkSemaphoreGetWin32HandleInfoKHR *info, HANDLE *out) {
    struct vn_semaphore *sem = vn_semaphore_from_handle(info->semaphore);
    if (!sem || !sem->win_export ||
        info->handleType != VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_OPAQUE_WIN32_BIT)
        return VK_ERROR_INVALID_EXTERNAL_HANDLE;
    *out = wxe_duplicate(wxe_payload(sem));
    return *out ? VK_SUCCESS : VK_ERROR_TOO_MANY_OBJECTS;
}

VkResult vn_ImportSemaphoreWin32HandleKHR(VkDevice device,
                                          const VkImportSemaphoreWin32HandleInfoKHR *info) {
    struct vn_semaphore *sem = vn_semaphore_from_handle(info->semaphore);
    if (!sem || sem->type != VK_SEMAPHORE_TYPE_BINARY || info->name ||
        info->handleType != VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_OPAQUE_WIN32_BIT ||
        info->flags & ~VK_SEMAPHORE_IMPORT_TEMPORARY_BIT)
        return VK_ERROR_INVALID_EXTERNAL_HANDLE;
    HANDLE copy = wxe_duplicate(info->handle);
    if (!copy)
        return VK_ERROR_INVALID_EXTERNAL_HANDLE;
    if (sem->win_temporary)
        CloseHandle(sem->win_temporary);
    sem->win_temporary = NULL;
    if (info->flags & VK_SEMAPHORE_IMPORT_TEMPORARY_BIT)
        sem->win_temporary = copy;
    else {
        if (sem->win_permanent)
            CloseHandle(sem->win_permanent);
        sem->win_permanent = copy;
    }
    return VK_SUCCESS;
}

// Keep renderer semaphores local. A native wait supplies an already
// satisfied temporary payload through the same Venus import used by WSI.
static VkResult wxe_wait_payload(struct vn_device *dev, struct vn_semaphore *sem) {
    HANDLE shared = wxe_payload(sem);
    if (!shared)
        return VK_SUCCESS;
    if (WaitForSingleObject(shared, INFINITE) != WAIT_OBJECT_0)
        return VK_ERROR_DEVICE_LOST;
    if (sem->win_temporary) {
        CloseHandle(sem->win_temporary);
        sem->win_temporary = NULL;
    }
    vn_semaphore_signal_wsi(dev, sem);
    return VK_SUCCESS;
}

static VkResult wxe_submit(struct vn_queue_submission *submit,
                           VkResult (*execute)(struct vn_queue_submission *)) {
    bool shared = false;
    for (unsigned i = 0; i < submit->batch_count && !shared; i++) {
        for (unsigned j = 0; j < vn_get_wait_semaphore_count(submit, i); j++)
            if (wxe_payload(vn_semaphore_from_handle(vn_get_wait_semaphore(submit, i, j))))
                shared = true;
        for (unsigned j = 0; j < vn_get_signal_semaphore_count(submit, i); j++)
            if (wxe_payload(vn_semaphore_from_handle(vn_get_signal_semaphore(submit, i, j))))
                shared = true;
    }
    if (!shared)
        return execute(submit);
    struct vn_queue *queue = vn_queue_from_handle(submit->queue_handle);
    struct vn_device *dev = (void *)queue->base.base.base.device;
    // Process batches in submission order so a later batch can wait on
    // a signal from this same call. Keep the fence on the last batch.
    for (unsigned i = 0; i < submit->batch_count; i++) {
        struct vn_queue_submission batch = *submit;
        batch.batch_count = 1;
        if (i + 1 < submit->batch_count)
            batch.fence_handle = VK_NULL_HANDLE;
        if (batch.batch_type == VK_STRUCTURE_TYPE_SUBMIT_INFO_2)
            batch.submit2_batches += i;
        else if (batch.batch_type == VK_STRUCTURE_TYPE_BIND_SPARSE_INFO)
            batch.sparse_batches += i;
        else
            batch.submit_batches += i;
        for (unsigned j = 0; j < vn_get_wait_semaphore_count(submit, i); j++) {
            VkResult result = wxe_wait_payload(
                dev, vn_semaphore_from_handle(vn_get_wait_semaphore(submit, i, j)));
            if (result != VK_SUCCESS)
                return result;
        }
        VkResult result = execute(&batch);
        if (result != VK_SUCCESS)
            return result;
        for (unsigned j = 0; j < vn_get_signal_semaphore_count(submit, i); j++) {
            VkSemaphore handle = vn_get_signal_semaphore(submit, i, j);
            HANDLE target = wxe_payload(vn_semaphore_from_handle(handle));
            if (!target)
                continue;
            // Consume the renderer-side binary signal before publishing
            // it to the other device. A queue idle fence proves completion.
            VkPipelineStageFlags stage = VK_PIPELINE_STAGE_ALL_COMMANDS_BIT;
            VkSubmitInfo drain = {.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
                                  .waitSemaphoreCount = 1,
                                  .pWaitSemaphores = &handle,
                                  .pWaitDstStageMask = &stage};
            result = vn_call_vkQueueSubmit(dev->primary_ring, submit->queue_handle, 1, &drain,
                                           VK_NULL_HANDLE);
            if (result != VK_SUCCESS)
                return result;
            result = vn_QueueWaitIdle(submit->queue_handle);
            if (result != VK_SUCCESS)
                return result;
            if (!ReleaseSemaphore(target, 1, NULL))
                return VK_ERROR_DEVICE_LOST;
        }
    }
    return VK_SUCCESS;
}
