// SPDX-License-Identifier: MIT
// SHLWAPI represents each HLS component on a 0..240 scale. A hue sector
// spans 40 units. COLORREF stores red in the least significant byte.
#include "dispatcher.h"

static int hue_delta(int distance, int range) {
    return (distance * 40 + range / 2) / range;
}

void WIN(ColorRGBToHLS, 16) ColorRGBToHLS(u32 rgb, u16 *hue, u16 *light, u16 *saturation) {
    int r = rgb & 255, g = (rgb >> 8) & 255, b = (rgb >> 16) & 255;
    int high = r > g ? r : g, low = r < g ? r : g;
    if (b > high) high = b;
    if (b < low) low = b;
    int range = high - low, sum = high + low;
    int h = 160, s = 0;
    if (range) {
        int denominator = sum <= 255 ? sum : 510 - sum;
        s = (range * 240 + denominator / 2) / denominator;
        int dr = hue_delta(high - r, range);
        int dg = hue_delta(high - g, range);
        int db = hue_delta(high - b, range);
        h = high == r ? db - dg : high == g ? 80 + dr - db : 160 + dg - dr;
        if (h < 0) h += 240;
    }
    if (hue) *hue = (u16)h;
    if (light) *light = (u16)((sum * 240 + 255) / 510);
    if (saturation) *saturation = (u16)s;
}

static u32 channel(int h, int low, int high) {
    h = (h + 240) % 240;
    int ramp = h < 40 ? h : h < 120 ? 40 : h < 160 ? 160 - h : 0;
    int value = low + ((high - low) * ramp + 20) / 40;
    return (u32)((value * 255 + 120) / 240);
}

u32 WIN(ColorHLSToRGB, 12) ColorHLSToRGB(u16 hue, u16 light, u16 saturation) {
    int l = light > 240 ? 240 : light;
    int s = saturation > 240 ? 240 : saturation;
    int high = l + (((l <= 120 ? l : 240 - l) * s + 120) / 240);
    int low = 2 * l - high;
    return channel(hue + 80, low, high) | (channel(hue, low, high) << 8)
           | (channel(hue - 80, low, high) << 16);
}

// N is in thousandths of the whole range, added to the lightness or, without
// ADD, the new one.
u32 WIN(ColorAdjustLuma, 12) ColorAdjustLuma(u32 rgb, int n, int add) {
    u16 hue, light, saturation;
    if (n > 1000) n = 1000;
    if (n < -1000) n = -1000;
    if (add && !n) return rgb;
    ColorRGBToHLS(rgb, &hue, &light, &saturation);
    int l = (add ? light : 0) + n * 240 / 1000;
    l = l < 0 ? 0 : l > 240 ? 240 : l;
    return ColorHLSToRGB(hue, (u16)l, saturation);
}
