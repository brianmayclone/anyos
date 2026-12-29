// SPDX-License-Identifier: MIT
// XInput for both widths. anyOS has no game pad service yet, so all four slots
// report the documented "not connected" state.
#ifdef _WIN64
#include <stdint.h>
typedef uint32_t u32;
#define WIN(name, bytes) /* The per-version export tables are linked separately. */
#else
#include "runtime.h"
#endif
enum { NOT_CONNECTED = 1167, BAD_ARGUMENTS = 160, EMPTY = 4306 };
static u32 slot(u32 user) { return user < 4 ? NOT_CONNECTED : BAD_ARGUMENTS; }
u32 WIN(XInputGetState, 8) XInputGetState(u32 user, void *state) { return (void)state, slot(user); }
u32 WIN(XInputSetState, 8) XInputSetState(u32 user, const void *motors) { return (void)motors, slot(user); }
u32 WIN(XInputGetCapabilities, 12) XInputGetCapabilities(u32 user, u32 flags, void *caps) {
    return (void)flags, (void)caps, slot(user);
}
void WIN(XInputEnable, 4) XInputEnable(int on) { (void)on; }
u32 WIN(XInputGetDSoundAudioDeviceGuids, 12) XInputGetDSoundAudioDeviceGuids(u32 user, void *out, void *in) {
    return (void)out, (void)in, slot(user);
}
u32 WIN(XInputGetBatteryInformation, 12) XInputGetBatteryInformation(u32 user, u32 type, void *info) {
    return (void)type, (void)info, slot(user);
}
// 0xff asks for any user. An empty queue is the answer without a pad.
u32 WIN(XInputGetKeystroke, 12) XInputGetKeystroke(u32 user, u32 reserved, void *key) {
    return (void)reserved, (void)key, user == 0xff ? (u32)EMPTY : slot(user);
}
#ifdef _WIN64
u32 XInputGetAudioDeviceIds(u32 user, void *render, u32 *nr, void *capture, u32 *nc) {
    return (void)render, (void)nr, (void)capture, (void)nc, slot(user);
}
#endif
