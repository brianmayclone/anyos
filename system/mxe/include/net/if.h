/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/socket.h>
#define IFNAMSIZ 16
struct ifreq { char ifr_name[16]; union { struct sockaddr ifru_addr; int ifru_flags; } ifr_ifru; };
struct ifconf { int ifc_len; union { char *ifcu_buf; struct ifreq *ifcu_req; } ifc_ifcu; };
#define ifc_buf ifc_ifcu.ifcu_buf
#define ifc_req ifc_ifcu.ifcu_req
#define ifr_addr ifr_ifru.ifru_addr
#define IFF_UP 1
#define IFF_LOOPBACK 8
#define IFF_RUNNING 0x40
#include <sys/cdefs.h>
__BEGIN_DECLS
struct if_nameindex { unsigned int if_index; char *if_name; };
struct if_nameindex *if_nameindex(void); void if_freenameindex(struct if_nameindex *);
unsigned int if_nametoindex(const char *name); char *if_indextoname(unsigned int i, char *name);
__END_DECLS
