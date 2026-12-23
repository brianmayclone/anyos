// SPDX-License-Identifier: MIT
// Shared by the 32-bit and the 64-bit runtime.
// SYSTEM_POWER_CAPABILITIES. The machine has a power button and can be
// switched off. Sleep states, a lid and batteries are not reported by WXE.
int WIN(GetPwrCapabilities, 4) GetPwrCapabilities(unsigned char *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    for (unsigned i = 0; i < 76; ++i) out[i] = 0;
    out[0] = 1; // PowerButtonPresent
    out[7] = 1; // SystemS5
    return 1;
}
