// SPDX-License-Identifier: MIT
// Access lists that the permission bits of a file can express.
#pragma once
#include <stdint.h>
// Whether a SID stands for root: Administrators, LocalSystem or uid 0.
int wxe_root_owner(const void *sid);
// Translates a list for an object of `group`. Returns 0 or a Windows error,
// 50 for a list that means something else than any mode anyOS passes on.
uint32_t wxe_list_mode(const void *list, int directory, uint32_t group, uint32_t *mode);
// The same for a directory that is being created.
uint32_t wxe_new_folder_mode(const void *list, uint32_t *mode);
// Translate a security descriptor supplied to CreateDirectoryW.
uint32_t wxe_directory_mode(const void *descriptor, uint32_t *mode);
// The file part of SetNamedSecurityInfoW.
uint32_t wxe_set_file_list(const uint16_t *path, uint32_t info, const void *owner, const void *group, const void *list);
