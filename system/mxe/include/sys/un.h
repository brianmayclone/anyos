/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/types.h>
struct sockaddr_un { unsigned char sun_len; __uint8_t sun_family; char sun_path[104]; };
