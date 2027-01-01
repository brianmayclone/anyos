// SPDX-License-Identifier: MIT
// One proof for four interfaces. Each of them fills in the functions below.
#ifndef PROOF_H
#define PROOF_H
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include "scene.h"

extern const char API[];
// Says what it uses with use_card(). 0 is a failure for all of these, and say() tells why.
int api_start(HWND window);
// Draws the scene. pixels: also read it back. show: also bring it to the window.
int api_scene(float angle, uint32_t *pixels, int show);
// Works off the chain of numbers, and waits for the end. pixels: also read it back.
int api_work(uint32_t rounds, uint32_t seed, uint32_t *pixels);
void api_end(void);

void say(const char *format, ...);
void use_card(const char *name, unsigned vendor, unsigned device, const char *more);
double now(void);

#define NEED(x) do { if (!(x)) return say("FAIL %s:%d %s", strrchr("/" __FILE__, '/') + 1, __LINE__, #x), 0; } while (0)
#define TRY(x) do { long r_ = (long)(x); if (r_ < 0) return say("FAIL %s:%d %08lx %s", strrchr("/" __FILE__, '/') + 1, __LINE__, r_, #x), 0; } while (0)
#endif
