// SPDX-License-Identifier: MIT
// GetEnvironmentStrings: an independent copy of the current variables.
// Requires ENV_NAMES (the startup block), ENV_ALLOC, ENV_FREE and ENV_QUERY.
#pragma once
typedef u16 *EnvironmentW;
typedef char *EnvironmentA;
static void *copy_environment(u32 ansi) {
    void *block = NULL;
    for (u32 cap = 0;;) {
        u32 need = ENV_QUERY(block, cap | ansi << 31);
        if (need && need <= cap)
            return block;
        if (block)
            ENV_FREE(block);
        block = need ? ENV_ALLOC(cap = need) : NULL;
        if (!block) {
            SetLastError(8);
            return NULL;
        }
    }
}
EnvironmentW WIN(GetEnvironmentStringsW, 0) GetEnvironmentStringsW(void) { return copy_environment(0); }
int WIN(FreeEnvironmentStringsW, 4) FreeEnvironmentStringsW(u16 *block) {
    if (!block) {
        SetLastError(87);
        return 0;
    }
    ENV_FREE(block);
    return 1;
}
int WIN(FreeEnvironmentStringsA, 4) FreeEnvironmentStringsA(char *block) {
    return FreeEnvironmentStringsW((u16 *)block);
}
