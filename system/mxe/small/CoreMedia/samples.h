// Films and sounds in memory: what a sample is (format), its bytes (block or picture) and its times.
#pragma once
#import <Foundation/Foundation.h>

typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
typedef struct { Time length, shown, decoded; } Timing;
typedef struct { Float64 rate; UInt32 kind, flags, packet_bytes, packet_frames, frame_bytes, channels, bits, reserved; } Sound;
typedef struct { UInt32 channels, bytes; void *data; } SoundBuffer;
typedef struct { UInt32 count; SoundBuffer buffers[1]; } SoundBuffers;
// Where memory comes from and who gets it back.
typedef struct __attribute__((packed, aligned(4))) { uint32_t version; void *(*make)(void *, size_t); void (*give)(void *, void *, size_t); void *info; } Source;

@interface MXEMediaFormat : NSObject { @public uint32_t kind, codec; int32_t width, height; NSDictionary *notes; Sound sound; NSData *layout, *cookie; } @end
@interface MXEBlock : NSObject { @public struct Part { char *memory; size_t length; CFTypeRef keep; void *own; Source source; bool frees, sourced; } *parts; size_t count, length; } @end
@interface MXESample : NSObject { @public MXEMediaFormat *format; MXEBlock *block; CFTypeRef image; long count, times, sizes; Timing *time; size_t *size; NSMutableArray *notes; bool ready, valid; OSStatus (*make)(CFTypeRef, void *); void *info; } @end

extern const Time kCMTimeInvalid, kCMTimeZero;
extern const CFStringRef kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms;
extern Time CMTimeMake(int64_t, int32_t), CMTimeAdd(Time, Time), CMTimeMultiply(Time, int32_t), CMTimeSubtract(Time, Time);
extern int32_t CMTimeCompare(Time, Time);
/// Sound as a sample. With separate channels, one lies behind the other. The caller releases it.
CFTypeRef MXESampleOfSound(NSData *data, const Sound *format, long count, Time time);
/// Width and height in a sequence parameter set of H.264 or HEVC, false if it cannot be read.
bool MXEMediaSize(const uint8_t *set, size_t length, bool hevc, int32_t *width, int32_t *height);
