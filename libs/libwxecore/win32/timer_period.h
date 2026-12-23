// SPDX-License-Identifier: MIT
// Multimedia timer resolution of WINMM, for PE32 and PE32+.
// anyOS already runs at 1000 Hz. Every supported request is satisfied
// without changing the system tick. Balance requests per process and period.
enum { PERIOD_MAX = 1000, TIMERR_NOCANDO = 97 };
static u32 period_users[PERIOD_MAX];

u32 WIN(timeGetDevCaps, 8) timeGetDevCaps(u32 *caps, u32 size) {
    if (!caps || size < 2 * sizeof(*caps)) return TIMERR_NOCANDO;
    caps[0] = 1;
    caps[1] = PERIOD_MAX;
    return 0;
}

static u32 change_period(u32 period, int begin) {
    if (!period || period > PERIOD_MAX) return TIMERR_NOCANDO;
    u32 *users = &period_users[period - 1];
    u32 old = __atomic_load_n(users, __ATOMIC_RELAXED);
    do {
        if (begin ? old == UINT32_MAX : old == 0) return TIMERR_NOCANDO;
    } while (!__atomic_compare_exchange_n(users, &old, begin ? old + 1 : old - 1,
                                          0, __ATOMIC_RELAXED, __ATOMIC_RELAXED));
    return 0;
}
u32 WIN(timeBeginPeriod, 4) timeBeginPeriod(u32 period) { return change_period(period, 1); }
u32 WIN(timeEndPeriod, 4) timeEndPeriod(u32 period) { return change_period(period, 0); }
