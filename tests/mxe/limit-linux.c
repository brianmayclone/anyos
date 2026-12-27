// A Linux program that a Mac program becomes: prints its limit of open files.
#include <stdio.h>
#include <sys/resource.h>
int main(void) { struct rlimit r = {0, 0}; getrlimit(RLIMIT_NOFILE, &r); printf("Linux limit %lu\n", (unsigned long)r.rlim_cur); return 0; }
