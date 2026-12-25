// SPDX-License-Identifier: MIT
// HttpClient and HttpBaseProtocolFilter. The filter sends through WinHTTP, so
// connections, cookies and the certificate check are the same for both.
#pragma once
#include "message.h"
u32 rt_client_activation(const u16 *name, u32 length, const RtId *, void **out);
// All classes of this folder.
u32 rt_web_activation(const u16 *name, u32 length, const RtId *, void **out);
