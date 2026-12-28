/* Shared by the guest and its host. Equal in 32 and 64 bits. */
#pragma once
typedef unsigned char u8;
typedef unsigned int u32;
typedef unsigned long long u64;

enum { CALCULATE, CALLS, TRAP, REPAIR, ODD, CHANGE, SEGMENT, WRITE, READ, STREAM, WATCH, COUNT, WRONG, DIVIDE, PART /* and the number of the part */ };
enum { UNALIGNED = 7, PARTS = 9 };
/* What WRONG does with the page at hole. */
enum { JUMP, LOAD, STORE, LOAD80, STORE80, COPY_FROM, COPY_TO, FILL, SAVE, LOAD16, LOCKED, ACROSS,
    /* loads whose result nobody uses */ TEST_IT, COMPARE, FORGET, FORGET16, FORGET80, PROBE, WRONGS };
enum { CALL_EXIT = 100, CALL_ADD, CALL_FORGET };
enum { CELLS = 1 << 16 };

struct task {
    u32 rounds, hole;
    u64 result, memory;
    double real;
    u32 cells[CELLS] __attribute__((aligned(4096)));
};

/* The kind is the exponent of the size in bytes and these. SHORT fills the
 * upper half of the dividend right before, as compilers do. */
enum { SIGNED = 4, SHORT = 8 };
struct division { u32 kind, failed; u64 low, high, by; };

void calculate(struct task *t);
void part(struct task *t, int number);
void divide(struct task *t);
