// The files of the app in the folders of the user, see shared.cpp. All of
// these return false or -2 for files that are like any other.
#pragma once
#include <string>
#include <sys/stat.h>
#include <sys/types.h>

// Ask the desktop for a connection, or take the one from the first process.
void axe_shared_start();
// The other end of a new connection for a further process, or -1.
int axe_shared_for_child();

int axe_shared_open(const char *path, int flags);
// Correct what the kernel said about `path`. False if the file is gone.
bool axe_shared_status(const char *path, struct stat *s);
// 0, or -1 with errno.
int axe_shared_unlink(const char *path);
int axe_shared_rename(const char *from, const char *to);
