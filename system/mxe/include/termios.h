/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/cdefs.h>
#include <sys/types.h>
typedef unsigned long tcflag_t, speed_t; typedef unsigned char cc_t;
#define NCCS 20
struct termios { tcflag_t c_iflag, c_oflag, c_cflag, c_lflag; cc_t c_cc[NCCS]; speed_t c_ispeed, c_ospeed; };
enum { VEOF, VEOL, VEOL2, VERASE, VWERASE, VKILL, VREPRINT, VINTR = 8, VQUIT, VSUSP, VDSUSP, VSTART, VSTOP, VLNEXT, VDISCARD, VMIN, VTIME, VSTATUS };
#define IGNBRK 0x1
#define BRKINT 0x2
#define INPCK 0x10
#define ISTRIP 0x20
#define INLCR 0x40
#define IGNCR 0x80
#define ICRNL 0x100
#define IXON 0x200
#define IXANY 0x800
#define IUTF8 0x4000
#define ECHOKE 0x1
#define ECHOCTL 0x40
#define IXOFF 0x400
#define OPOST 0x1
#define ONLCR 0x2
#define CSIZE 0x300
#define CS8 0x300
#define CREAD 0x800
#define PARENB 0x1000
#define ECHOE 0x2
#define ECHOK 0x4
#define ECHO 0x8
#define ECHONL 0x10
#define ISIG 0x80
#define ICANON 0x100
#define IEXTEN 0x400
#define TOSTOP 0x400000
#define NOFLSH 0x80000000
enum { TCSANOW, TCSADRAIN, TCSAFLUSH }; enum { TCIFLUSH = 1, TCOFLUSH, TCIOFLUSH };
__BEGIN_DECLS
int tcgetattr(int, struct termios *), tcsetattr(int, int, const struct termios *), tcflush(int, int), tcdrain(int), tcsendbreak(int, int);
speed_t cfgetispeed(const struct termios *), cfgetospeed(const struct termios *); int cfsetispeed(struct termios *, speed_t), cfsetospeed(struct termios *, speed_t); void cfmakeraw(struct termios *);
pid_t tcgetpgrp(int); int tcsetpgrp(int, pid_t); pid_t tcgetsid(int);
int cfsetspeed(struct termios *, speed_t);
__END_DECLS
