/* Private LXE filesystem probe. Run one mode on a fresh guest disk. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <sys/stat.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "FS2789 FAIL line=%d errno=%d\n", __LINE__, errno); exit(1); } } while (0)
#ifdef HOST_CONTROL
enum { N=8 };
#else
enum { N=1024 };
#endif
enum { BLOCK=65536, SMALL=4096 };
static unsigned char expected[N][BLOCK], received[N][BLOCK];
static char files[N][20];

static uint64_t stamp(void) {
    struct timespec ts;
    CHECK(clock_gettime(CLOCK_MONOTONIC,&ts)==0);
    return (uint64_t)ts.tv_sec*1000000000 + ts.tv_nsec;
}
static void put(void) {
    int fd=open("seq",O_CREAT|O_EXCL|O_WRONLY,0600);
    CHECK(fd>=0);
    for (int i=0;i<N;i++) CHECK(write(fd,expected[i],BLOCK)==BLOCK);
    CHECK(fsync(fd)==0);
    CHECK(close(fd)==0);
}
static void eof(int fd) {
    unsigned char extra;
    CHECK(read(fd,&extra,1)==0);
    CHECK(close(fd)==0);
}
static void get(void) {
    int fd=open("seq",O_RDONLY);
    CHECK(fd>=0);
    for (int i=0;i<N;i++) CHECK(read(fd,received[i],BLOCK)==BLOCK);
    eof(fd);
}
static void small(void) {
    for (int i=0;i<N;i++) {
        int fd=open(files[i],O_CREAT|O_EXCL|O_WRONLY,0600);
        CHECK(fd>=0);
        CHECK(write(fd,expected[i],SMALL)==SMALL);
        CHECK(close(fd)==0);
    }
    for (int i=0;i<N;i++) {
        int fd=open(files[i],O_RDONLY);
        CHECK(fd>=0);
        CHECK(read(fd,received[i],SMALL)==SMALL);
        eof(fd);
    }
    for (int i=0;i<N;i++) CHECK(unlink(files[i])==0);
}
int main(int argc,char **argv) {
    CHECK(argc==2);
    int reading=!strcmp(argv[1],"read"), writing=!strcmp(argv[1],"write");
    CHECK(reading||writing||!strcmp(argv[1],"small"));
    int size=reading||writing?BLOCK:SMALL;
    char dir[]="fs2789-XXXXXX";
#ifndef HOST_CONTROL
    CHECK(chdir("/var/tmp")==0);
#endif
    CHECK(mkdtemp(dir)!=NULL);
    CHECK(chdir(dir)==0);
    uint32_t state=23;
    for(int i=0;i<N;i++) {
        CHECK(snprintf(files[i],sizeof files[i],"f%04d",i)==5);
        for(int j=0;j<size;j++) {
            state=state*1664525u+1013904223u;
            expected[i][j]=(unsigned char)(state>>24);
        }
        memset(received[i],0xa5,size);
    }
    if(reading) {
        put();
        get();
        CHECK(memcmp(expected,received,sizeof expected)==0);
        memset(received,0xa5,sizeof received);
    }
    printf("FS2789 BEGIN %s n=%d block=%d\n",argv[1],N,size);
    CHECK(fflush(stdout)==0);
    uint64_t start=stamp();
    if(reading) get();
    else if(writing) put();
    else small();
    uint64_t end=stamp();
    CHECK(end>start);
    if(writing) get();
#ifdef HOST_CONTROL
    if(getenv("INJECT")) received[N-1][size-1]^=1;
#endif
    for(int i=0;i<N;i++) CHECK(memcmp(expected[i],received[i],size)==0);
    if(reading||writing) CHECK(unlink("seq")==0);
    CHECK(chdir("..")==0);
    CHECK(rmdir(dir)==0);
    printf("FS2789 END %s start_ns=%llu end_ns=%llu elapsed_ns=%llu PASS\n",
        argv[1],(unsigned long long)start,(unsigned long long)end,(unsigned long long)(end-start));
    return 0;
}
