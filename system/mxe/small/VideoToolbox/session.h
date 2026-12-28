// What the sessions of VideoToolbox share.
#pragma once
#include "../CoreMedia/samples.h"
#include "../../video/video.h"
#include <dispatch/dispatch.h>

enum { BAD_ARGUMENT = -12902, NO_SESSION = -12903, NO_DECODER = -12906, BAD_PICTURE = -12909, NO_CONVERSION = -12905, NOT_SUPPORTED = -12900 };
extern int32_t CVPixelBufferLockBaseAddress(CFTypeRef, uint64_t), CVPixelBufferUnlockBaseAddress(CFTypeRef, uint64_t);
extern uint64_t _mxe_video(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d);

/// Keeps what a program sets.
@interface MXEVideoSession : NSObject { @public NSMutableDictionary *settings; bool ended; } @end
/// Points to the memory of a picture of Core Video.
MXEVideoTarget MXEVideoPlaces(CFTypeRef picture);
/// The matrix of ITU-T H.273 that the notes on a picture name, 2 if there is none.
int MXEVideoMatrix(CFTypeRef picture);
/// The settings that an encoder knows, empty for other sessions.
NSDictionary *MXEVideoSettings(CFTypeRef session);
