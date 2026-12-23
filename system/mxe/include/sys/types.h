/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

#include <sys/_types.h>
#include <stddef.h>
#include <stdint.h>
typedef unsigned char u_char; typedef unsigned short u_short, ushort; typedef unsigned int u_int, uint; typedef unsigned long u_long;
typedef __int64_t quad_t; typedef __uint64_t u_quad_t;
typedef __uint8_t u_int8_t; typedef __uint16_t u_int16_t; typedef __uint32_t u_int32_t; typedef __uint64_t u_int64_t;
typedef __darwin_ssize_t ssize_t; typedef __darwin_time_t time_t; typedef __darwin_clock_t clock_t;
typedef __int64_t off_t, blkcnt_t; typedef __int32_t blksize_t, dev_t, pid_t; typedef __uint64_t ino_t, ino64_t;
typedef __uint32_t uid_t, gid_t, id_t, useconds_t, fixpt_t; typedef __uint16_t mode_t, nlink_t; typedef __int32_t suseconds_t, key_t;
typedef unsigned int fsblkcnt_t, fsfilcnt_t; typedef char *caddr_t; typedef __int32_t daddr_t, segsz_t, swblk_t;
#define major(x) ((int)(((unsigned)(x) >> 24) & 0xff))
#define minor(x) ((int)((x) & 0xffffff))
#define makedev(x, y) ((dev_t)(((x) << 24) | (y)))
