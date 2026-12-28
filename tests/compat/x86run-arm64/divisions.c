/* Chooses the divisions for divide.c and knows what an x86 processor does. */
#include "divisions.h"
#include <stdio.h>
#include <string.h>

typedef __int128 s128;
typedef unsigned __int128 u128;

static u64 seed;

static u64 any(void) {
    seed ^= seed << 13, seed ^= seed >> 7, seed ^= seed << 17;
    return seed;
}

/* Numbers near the limits of all sizes, and any others. */
static u64 number(void) {
    u64 r = any(), n = r >> 60 & 1 ? 1ull << (r & 63) : any() >> (r & 63);
    n += (long)(r >> 8 & 3) - 1;
    return r >> 61 & 1 ? -n : n;
}

static u128 cut(u128 value, int bits) {
    return bits == 128 ? value : value & (((u128)1 << bits) - 1);
}

static s128 extended(u128 value, int bits) {
    return (s128)(value << (128 - bits)) >> (128 - bits);
}

static struct division choose(u32 index, int wide) {
    struct division d = {.kind = index % 16};
    if (!wide && (d.kind & 3) == 3) d.kind -= 1;
    int bits = 8 << (d.kind & 3), sign = d.kind & SIGNED;
    d.low = number(), d.high = number(), d.by = number();
    if (index & 16) {
        /* A quotient right at the limit */
        s128 limit = (s128)1 << (sign ? bits - 1 : bits), by = sign ? extended(d.by, bits) : (s128)cut(d.by, bits);
        s128 size = by < 0 ? -by : by, rest = size ? any() % (u64)size : 0;
        int below = sign && any() & 1;
        u128 dividend = (u128)limit * size + (any() & 1 ? rest : -rest) + (below && any() & 1 ? size : 0);
        if (below) dividend = -dividend;
        if (by < 0) dividend = -dividend;
        if (bits == 8) d.low = (d.low & ~0xffffull) | (u64)cut(dividend, 16);
        else d.low = (u64)dividend, d.high = (u64)cut(dividend >> bits, 64);
    }
    if (!wide) d.low = (u32)d.low, d.high = (u32)d.high, d.by = (u32)d.by;
    return d;
}

/* A register after an instruction wrote its lower bits. */
static u64 written(u64 old, u128 value, int bits) {
    return bits >= 32 ? (u64)cut(value, bits) : (old >> bits << bits) | (u64)cut(value, bits);
}

/* The registers before the division, and whether it works. */
static int divided(struct division *before, struct division *after) {
    int bits = 8 << (before->kind & 3), sign = before->kind & SIGNED;
    if (before->kind & SHORT && bits > 8)
        before->high = sign ? written(before->high, extended(before->low, bits) >> 64, bits) : 0;
    u128 dividend = bits == 8 ? cut(before->low, 16) : cut(before->low, bits) | cut(before->high, bits) << bits;
    s128 quotient, rest;
    *after = *before;
    if (!cut(before->by, bits)) return 0;
    if (sign) {
        s128 from = extended(dividend, 2 * bits), by = extended(before->by, bits);
        if (by == -1 && from == (s128)((u128)1 << 127)) return 0;
        quotient = from / by, rest = from % by;
        if (quotient != extended(quotient, bits)) return 0;
    } else {
        u128 by = cut(before->by, bits), q = dividend / by;
        if (q != cut(q, bits)) return 0;
        quotient = q, rest = dividend % by;
    }
    if (bits == 8) after->low = written(before->low, cut(quotient, 8) | cut(rest, 8) << 8, 16);
    else after->low = written(before->low, quotient, bits), after->high = written(before->high, rest, bits);
    return 1;
}

void divisions_choose(struct task *task, int wide) {
    seed = 0x9e3779b97f4a7c15;
    task->rounds = CELLS * sizeof(u32) / sizeof(struct division);
    for (u32 i = 0; i < task->rounds; i++) ((struct division *)task->cells)[i] = choose(i, wide);
}

int divisions_failed(struct task *task, x86_thread *thread, const x86_event *event) {
    struct division before = ((struct division *)task->cells)[task->result], after;
    x86_state s;
    x86_get_state(thread, &s);
    u64 length = s.reg[X86_RBX] - s.rip;
    ((struct division *)task->cells)[task->result].failed++;
    divided(&before, &after);
    int right = event->reason == X86_TRAP && event->trap == 0 && (length == 2 || length == 3) && s.reg[X86_RAX] == before.low &&
                s.reg[X86_RDX] == before.high && s.reg[X86_RCX] == before.by;
    if (!right) {
        printf("     division %llu of kind %u: event %d, trap %d, %lld bytes, %llx:%llx by %llx\n", task->result, before.kind,
               event->reason, (int)event->trap, length, (u64)s.reg[X86_RDX], (u64)s.reg[X86_RAX], (u64)s.reg[X86_RCX]);
        return 0;
    }
    s.rip = s.reg[X86_RBX];
    x86_set_state(thread, &s);
    return 1;
}

int divisions_right(const struct task *task, int wide) {
    int wrong = 0, failed = 0;
    seed = 0x9e3779b97f4a7c15;
    for (u32 i = 0; i < task->rounds; i++) {
        struct division before = choose(i, wide), after, is = ((const struct division *)task->cells)[i];
        int works = divided(&before, &after);
        failed += !works;
        if (is.failed == !works && is.low == after.low && is.high == after.high) continue;
        if (wrong++ < 5)
            printf("     kind %u, %llx:%llx by %llx: %llx, %llx, failed %u instead of %llx, %llx, failed %d\n", before.kind, before.high,
                   before.low, before.by, is.low, is.high, is.failed, after.low, after.high, !works);
    }
    printf("     %u divisions, %d of them impossible\n", task->rounds, failed);
    return !wrong && failed > 100;
}
