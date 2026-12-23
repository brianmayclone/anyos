// SPDX-License-Identifier: MIT
// Build with cc -static, run in the guest with lxe run /opt/ipc-test.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <assert.h>
#include <errno.h>
#include <stdio.h>
#include <sys/sem.h>
#include <sys/shm.h>
#include <sys/wait.h>
#include <unistd.h>

static int listener(void) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    assert(fd >= 0);
    struct sockaddr_in addr = {.sin_family=AF_INET, .sin_addr.s_addr=htonl(INADDR_LOOPBACK)};
    socklen_t len = sizeof addr;
    assert(bind(fd, (void *)&addr, len) == 0);
    assert(getsockname(fd, (void *)&addr, &len) == 0);
    assert(addr.sin_port != 0 && addr.sin_addr.s_addr == htonl(INADDR_LOOPBACK));
    assert(listen(fd, 1) == 0);
    return ntohs(addr.sin_port);
}

int main(void) {
    int a = listener();
    int b = listener();
    assert(a != b);
    int id = shmget(IPC_PRIVATE, sizeof(int), IPC_CREAT | 0600);
    assert(id >= 0);
    int *p = shmat(id, NULL, 0);
    const int *q = shmat(id, NULL, SHM_RDONLY);
    assert(p != (void *)-1 && q != (void *)-1 && p != q);
    *p = 12;
    assert(*q == 12);
    struct shmid_ds ds;
    assert(shmctl(id, IPC_STAT, &ds) == 0);
    assert(ds.shm_segsz == sizeof(int) && ds.shm_nattch == 2 && ds.shm_cpid == getpid() && ds.shm_lpid == getpid());
    assert((ds.shm_perm.mode & 0777) == 0600 && ds.shm_perm.uid == geteuid() && ds.shm_ctime && ds.shm_atime && !ds.shm_dtime);
    assert(shmctl(id + 1000, IPC_STAT, &ds) == -1 && errno == EINVAL);
    // The way QSharedMemory opens a block: by key, then with the size 0.
    key_t key = ftok("/tmp", 'Q');
    int named = shmget(key, 100, 0600 | IPC_CREAT | IPC_EXCL);
    assert(named >= 0 && shmget(key, 100, 0600 | IPC_CREAT | IPC_EXCL) == -1 && errno == EEXIST);
    assert(shmget(key, 0, 0600) == named);
    void *block = shmat(named, NULL, 0);
    assert(block != (void *)-1 && shmctl(named, IPC_STAT, &ds) == 0 && ds.shm_segsz == 100);
    assert(shmdt(block) == 0 && shmctl(named, IPC_RMID, NULL) == 0);
    int sem = semget(IPC_PRIVATE, 2, IPC_CREAT | 0600);
    assert(sem >= 0 && semctl(sem, 0, SETVAL, 1) == 0);
    struct sembuf ops[] = {{0, -1, SEM_UNDO}, {1, -1, 0}};
    struct timespec timeout = {.tv_nsec=20000000};
    assert(semtimedop(sem, ops, 2, &timeout) == -1 && errno == EAGAIN);
    assert(semctl(sem, 0, GETVAL) == 1);
    pid_t pid = fork();
    assert(pid >= 0);
    if (!pid) {
        assert(semop(sem, ops, 1) == 0);
        *p = 42;
        _exit(0);
    }
    int status;
    assert(waitpid(pid, &status, 0) == pid && status == 0);
    assert(*q == 42);
    assert(semctl(sem, 0, GETVAL) == 1);
    assert(semctl(sem, 0, IPC_RMID) == 0);
    assert(shmctl(id, IPC_RMID, NULL) == 0);
    assert(shmdt(p) == 0 && *q == 42);
    assert(shmdt(q) == 0);
    puts("linux-ipc: PASS");
}
