/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>

struct winsize { unsigned short ws_row, ws_col, ws_xpixel, ws_ypixel; };
#define TIOCGWINSZ 0x40087468UL
#define TIOCNOTTY 0x20007471UL
#define TIOCSCTTY 0x20007461UL
#define FIONREAD 0x4004667fUL
#define FIONBIO 0x8004667eUL
__BEGIN_DECLS

int ioctl(int, unsigned long, ...);
__END_DECLS
