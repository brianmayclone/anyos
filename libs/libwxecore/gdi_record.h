// SPDX-License-Identifier: MIT
// Contexts that record a metafile. They keep their state like any other, but
// have no pixels: what would be drawn becomes a record of the file.
#pragma once
#ifdef WXE_HOST_TEST
#define RECORD(d, call) ((void)0)
#define RECORD_STATE(d, type, ...) ((void)0)
#define RECORD_FORGET(object) ((void)0)
#else
#define RECORD(d, call)                       \
  do {                                        \
    Recorder *m = (d) ? (d)->recorder : NULL; \
    if (m) return call;                       \
  } while (0)
#define RECORD_STATE(d, type, ...)                                                    \
  do {                                                                                \
    if ((d)->recorder)                                                                \
      wxe_meta_state((d)->recorder, type, (const int[]){__VA_ARGS__}, sizeof((int[]){__VA_ARGS__})); \
  } while (0)
#define RECORD_FORGET(object) wxe_meta_forget(object)
#endif
