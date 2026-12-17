// SPDX-License-Identifier: MIT
// Build dynamically with glibc. A normal networked anyOS guest must return a
// loopback and an active IPv4 interface through glibc's unmodified getifaddrs.
#include <ifaddrs.h>
#include <net/if.h>
#include <netinet/in.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    struct ifaddrs *list;
    if (getifaddrs(&list)) {
        perror("getifaddrs");
        return 1;
    }
    int loopback = 0, active = 0;
    for (struct ifaddrs *a = list; a; a = a->ifa_next) {
        if (!a->ifa_name || !a->ifa_addr || a->ifa_addr->sa_family != AF_INET)
            continue;
        if (!a->ifa_netmask || !(a->ifa_flags & IFF_UP))
            continue;
        unsigned addr = ntohl(((struct sockaddr_in *)a->ifa_addr)->sin_addr.s_addr);
        unsigned mask = ntohl(((struct sockaddr_in *)a->ifa_netmask)->sin_addr.s_addr);
        if (a->ifa_flags & IFF_LOOPBACK)
            loopback |= !strcmp(a->ifa_name, "lo") && addr == 0x7f000001 && mask == 0xff000000;
        else
            active |= (a->ifa_flags & IFF_RUNNING) && addr && mask;
    }
    freeifaddrs(list);
    if (!loopback || !active) {
        fprintf(stderr, "interfaces: loopback=%d active=%d\n", loopback, active);
        return 2;
    }
    puts("LXE_INTERFACES_OK");
    return 0;
}
