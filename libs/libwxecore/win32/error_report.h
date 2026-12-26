// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>
// Whether the program was started with WXE_ERRORS=1.
int wxe_error_report(void);
// Reports the code place that refuses a call, if WXE_ERRORS=1 asks for it.
void wxe_report_failure(const void *place, uint32_t code);
void WxeSetLastError(uint32_t code);
// Reports whether an application hive has a key or value.
void wxe_report_key(const uint16_t *path, int found);
// An answer that programs do not show: WHAT, then at most ten values in hex.
void wxe_report_values(const char *what, uint32_t count, const uint32_t *values);
