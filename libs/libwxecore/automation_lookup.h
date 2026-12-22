// SPDX-License-Identifier: MIT
#pragma once
#include "automation_abi.h"

// The PE32 installer and COM runtime share one image. Only the local process
// supplies the resource or opens its registered file, never the remote peer.
int wxe_automation_read(const void *iid, int server, void *target, unsigned capacity);
static int wxe_abi_lookup(WxeInterface *out, const Guid *iid, int server) {
    unsigned char data[WXE_ABI_MAX_BYTES];
    int n = wxe_automation_read(iid, server, data, sizeof data);
    return n > 0 && wxe_abi_decode(out, iid, data, (unsigned)n);
}
