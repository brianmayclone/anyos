// SPDX-License-Identifier: MIT
// Placeholders are files whose contents are still in a cloud. anyOS file
// systems have none, a program can still say how it wants to see them.
#include "dispatcher.h"
enum { AS_DEFAULT, DISGUISE, EXPOSE };
static signed char mode = DISGUISE;

signed char WIN(RtlQueryProcessPlaceholderCompatibilityMode, 0) RtlQueryProcessPlaceholderCompatibilityMode(void) {
    return __atomic_load_n(&mode, __ATOMIC_ACQUIRE);
}
// Returns the previous mode or a negative error.
signed char WIN(RtlSetProcessPlaceholderCompatibilityMode, 4) RtlSetProcessPlaceholderCompatibilityMode(signed char next) {
    if (next < AS_DEFAULT || next > EXPOSE) return -1; // PHCM_ERROR_INVALID_PARAMETER
    return __atomic_exchange_n(&mode, next, __ATOMIC_ACQ_REL);
}
