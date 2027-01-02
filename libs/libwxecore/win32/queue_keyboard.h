// SPDX-License-Identifier: MIT
// Windows sets all upper bits of a key that is down. Qt looks at 0x80.
enum { KEY_DOWN = -128 };
short WIN(GetKeyState, 4) GetKeyState(int vk) {
    if ((unsigned)vk >= 256) return 0;
    // Shift, Ctrl and Alt are queue input too. Querying the latest host
    // window loses modifiers when an app creates hidden helper windows.
    if (vk && vk != 3 && vk < 7) {
        int down = queue_button(vk);
        if (down < 0) down = WxeGetKeyState(vk) < 0;
        return down ? KEY_DOWN : 0;
    }
    int index = vk == 0x14 ? 0 : vk == 0x90 ? 1 : vk == 0x91 ? 2 : -1;
    short lock = index >= 0 ? WxeGetKeyState(vk) : 0;
    enter();
    unsigned slot = queue_slot(me());
    if (index >= 0) {
        if (slot < THREADS) {
            lock ^= queue_flips[slot][index];
            if (queue_keys[slot][vk] & 0x80) lock |= KEY_DOWN;
        }
        leave();
        return lock;
    }
    unsigned state = slot < THREADS ? queue_keys[slot][vk] : 0;
    leave();
    return (short)((state & 0x80 ? KEY_DOWN : 0) | (state & 1));
}

// Replaces the key state of the calling thread's queue. Mouse buttons stay
// with the native host. The lock keys do too, but this queue sees
// them turned over if the program asked for the other state.
int WIN(SetKeyboardState, 4) SetKeyboardState(const unsigned char *state) {
    if (!state) return fail(87);
    if (!ensure_queue()) return 0;
    const short caps = WxeGetKeyState(0x14), num = WxeGetKeyState(0x90), scroll = WxeGetKeyState(0x91);
    enter();
    unsigned slot = queue_slot(me());
    if (slot < THREADS) {
        __builtin_memcpy(queue_keys[slot], state, 256);
        queue_flips[slot][0] = (caps ^ state[0x14]) & 1;
        queue_flips[slot][1] = (num ^ state[0x90]) & 1;
        queue_flips[slot][2] = (scroll ^ state[0x91]) & 1;
    }
    leave();
    return slot < THREADS ? 1 : fail(8);
}

int WIN(GetKeyboardState, 4) GetKeyboardState(unsigned char *state) {
    if (!state) return fail(87);
    enter();
    unsigned slot = queue_slot(me());
    if (slot < THREADS) __builtin_memcpy(state, queue_keys[slot], 256);
    else __builtin_memset(state, 0, 256);
    leave();
    // Buttons and the lock keys come from the native host.
    static const unsigned char keys[] = {1, 2, 4, 5, 6, 0x14, 0x90, 0x91};
    for (unsigned i = 0; i < sizeof keys; ++i) {
        short value = GetKeyState(keys[i]);
        state[keys[i]] = (value < 0 ? 0x80 : 0) | (value & 1);
    }
    return 1;
}
