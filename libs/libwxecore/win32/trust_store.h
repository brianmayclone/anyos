// SPDX-License-Identifier: MIT
// Microsoft's two code signing roots and the revocation lists below them, in
// C:\Windows\WXETrust. The files are untrusted: authenticode.c accepts only
// the roots that it knows by their digest, and checks every list's signature.
#pragma once
#include "authenticode.h"
// Downloads what is missing or older than a few days, at most once in a while.
// The files that are there stay if that fails.
void wxe_refresh_trust(void);
void wxe_load_trust(AuthStore *store);
void wxe_free_trust(AuthStore *store);
