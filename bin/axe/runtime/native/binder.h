// Binder between the processes of one app, and to other containers.
#pragma once
#include <stdint.h>
#include <sys/types.h>

// The object that other processes reach first.
void axe_binder_root(uint64_t object, uint64_t cookie);
// In a further process: the handle of the root of the first. -1 in the first.
int axe_binder_parent();
bool axe_binder_first();
// The number for another process, and the socket that leads to it.
unsigned axe_binder_number();
void axe_binder_attach(unsigned process, int fd, pid_t pid, bool isolated);
// The object that other containers reach first.
void axe_binder_peer_root(uint64_t object, uint64_t cookie);
// The socket leads to the first process of another container. Its calls arrive
// with this user. Returns the handle of what it offers to us, or -1.
int axe_binder_connect(int fd, uid_t uid);
