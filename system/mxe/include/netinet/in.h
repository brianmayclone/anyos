/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <sys/socket.h>
typedef __uint16_t in_port_t; typedef __uint32_t in_addr_t;
struct in_addr { in_addr_t s_addr; };
struct in6_addr { union { __uint8_t __u6_addr8[16]; __uint16_t __u6_addr16[8]; __uint32_t __u6_addr32[4]; } __u6_addr; };
#define s6_addr __u6_addr.__u6_addr8
struct sockaddr_in { __uint8_t sin_len; sa_family_t sin_family; in_port_t sin_port; struct in_addr sin_addr; char sin_zero[8]; };
struct sockaddr_in6 { __uint8_t sin6_len; sa_family_t sin6_family; in_port_t sin6_port; __uint32_t sin6_flowinfo; struct in6_addr sin6_addr; __uint32_t sin6_scope_id; };
#define INADDR_ANY 0u
#define INADDR_LOOPBACK 0x7f000001u
#define INADDR_BROADCAST 0xffffffffu
#define INADDR_NONE 0xffffffffu
#define INET_ADDRSTRLEN 16
#define INET6_ADDRSTRLEN 46
#define IPPROTO_IP 0
#define IPPROTO_ICMP 1
#define IPPROTO_TCP 6
#define IPPROTO_UDP 17
#define IPPROTO_IPV6 41
#define IPV6_V6ONLY 27
#ifndef htons
#define htons(x) ((__uint16_t)__builtin_bswap16(x))
#define ntohs(x) ((__uint16_t)__builtin_bswap16(x))
#define htonl(x) ((__uint32_t)__builtin_bswap32(x))
#define ntohl(x) ((__uint32_t)__builtin_bswap32(x))
#endif
__BEGIN_DECLS
extern const struct in6_addr in6addr_any, in6addr_loopback;
__END_DECLS
