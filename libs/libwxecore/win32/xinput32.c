// SPDX-License-Identifier: MIT
// XInput for PE32. anyOS has no game pad service yet, so all four slots
// report the documented "not connected" state.
#include "runtime.h"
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
