/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#define TZDIR "/usr/share/zoneinfo"
#define TZDEFAULT "/etc/localtime"
struct tzhead { char tzh_magic[4], tzh_version[1], tzh_reserved[15], tzh_ttisgmtcnt[4], tzh_ttisstdcnt[4], tzh_leapcnt[4], tzh_timecnt[4], tzh_typecnt[4], tzh_charcnt[4]; };
