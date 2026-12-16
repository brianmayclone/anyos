/* PID 1 for the AVM direct Linux boot regression. */
#include <unistd.h>
#include <sys/reboot.h>
#include <termios.h>

int main(void) {
    static const char message[] = "AVM LINUX PASS\n";
    if (write(1, message, sizeof(message) - 1) != sizeof(message) - 1) return 1;
    tcdrain(1);
    sleep(1);
    reboot(RB_POWER_OFF);
    for (;;) pause();
}
