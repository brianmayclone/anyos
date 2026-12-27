// A player for whole sound files. It reads uncompressed WAV files.
#include "sound.h"
static uint32_t word(const UInt8 *p, int n) { uint32_t v = 0; for (int i = 0; i < n; i++) v |= (uint32_t)p[i] << 8 * i; return v; }
@interface AVAudioPlayer : NSObject { NSData *_data; NSURL *_url; Player _player; const UInt8 *_sound; UInt32 _frames; _Atomic UInt32 _at; float _loud; NSInteger _loops; _Atomic NSInteger _left; id _delegate; }
@end
@implementation AVAudioPlayer
- (id)initWithData:(NSData *)d error:(NSError **)e {
  if (!(self = [super init])) return nil; _data = [d copy]; _loud = 1; const UInt8 *p = [_data bytes]; size_t n = [_data length], at = 12; Format *f = &_player.format;
  if (n > 44 && !memcmp(p, "RIFF", 4) && !memcmp(p + 8, "WAVE", 4)) while (at + 8 <= n && !_sound) {
    size_t len = word(p + at + 4, 4), room = n - at - 8; const UInt8 *q = p + at + 8; if (len > room) len = room; uint32_t kind = len >= 16 ? word(q, 2) : 0; if (kind == 0xfffe && len >= 26) kind = word(q + 24, 2);
    if (!memcmp(p + at, "fmt ", 4) && (kind == 1 || kind == 3)) { UInt32 bits = word(q + 14, 2), wide = word(q + 12, 2); *f = (Format){word(q + 4, 4), 'lpcm', kind == 3 ? FLOATS | PACKED : bits == 8 ? PACKED : SIGNED | PACKED, wide, 1, wide, word(q + 2, 2), bits, 0}; }
    if (!memcmp(p + at, "data", 4) && f->frame_bytes) { _sound = q; _frames = (UInt32)(len / f->frame_bytes); } at += 8 + len + (len & 1);
  }
  if (!_sound || !usable(f)) { if (e) *e = [NSError errorWithDomain:NSOSStatusErrorDomain code:'typ?' userInfo:nil]; [self release]; return nil; } return self;
}
- (id)initWithContentsOfURL:(NSURL *)u error:(NSError **)e { NSData *d = [NSData dataWithContentsOfURL:u options:0 error:e]; if (!d) { [self release]; return nil; } if ((self = [self initWithData:d error:e])) _url = [u retain]; return self; }
- (id)initWithContentsOfURL:(NSURL *)u fileTypeHint:(NSString *)t error:(NSError **)e { return [self initWithContentsOfURL:u error:e]; } - (id)initWithData:(NSData *)d fileTypeHint:(NSString *)t error:(NSError **)e { return [self initWithData:d error:e]; }
- (void)dealloc { player_stop(&_player); [_player.pull release]; [_data release]; [_url release]; [super dealloc]; }
- (BOOL)prepareToPlay { return YES; } - (BOOL)isPlaying { return atomic_load(&_player.running); } - (float)volume { return _loud; } - (void)setVolume:(float)v { _loud = v; atomic_store(&_player.volume, v); } - (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; } - (NSURL *)url { return _url; } - (NSData *)data { return _data; }
- (NSInteger)numberOfLoops { return _loops; } - (void)setNumberOfLoops:(NSInteger)n { _loops = n; atomic_store(&_left, n); } - (NSTimeInterval)duration { return _frames / _player.format.rate; } - (NSTimeInterval)currentTime { return atomic_load(&_at) / _player.format.rate; } - (NSUInteger)numberOfChannels { return _player.format.channels; }
- (void)setCurrentTime:(NSTimeInterval)t { atomic_store(&_at, (UInt32)fmin(fmax(t, 0) * _player.format.rate, _frames)); }
- (void)_over { if (!atomic_load(&_player.running)) return; player_stop(&_player); atomic_store(&_at, 0); if ([_delegate respondsToSelector:@selector(audioPlayerDidFinishPlaying:successfully:)]) [_delegate audioPlayerDidFinishPlaying:self successfully:YES]; }
- (void)audioPlayerDidFinishPlaying:(id)p successfully:(BOOL)y { }
- (BOOL)play {
  if ([self isPlaying]) return YES; __block AVAudioPlayer *me = self; atomic_store(&_player.volume, _loud); atomic_store(&_left, _loops); _player.frames = 1024; [_player.pull release]; __block BOOL told = NO;
  _player.pull = [^OSStatus(UInt32 *flags, const Stamp *when, UInt32 n, Buffers *into) {
    UInt32 size = me->_player.format.frame_bytes, done = 0; while (done < n) { UInt32 at = atomic_load(&me->_at), k = MIN(n - done, me->_frames - MIN(at, me->_frames)); memcpy((UInt8 *)into->buffers[0].data + done * size, me->_sound + (size_t)at * size, (size_t)k * size); done += k; atomic_store(&me->_at, at + k);
      if (done < n) { if (me->_frames && atomic_load(&me->_left)) { atomic_fetch_sub(&me->_left, 1); atomic_store(&me->_at, 0); continue; } if (!told) { told = YES; dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100000000), dispatch_get_main_queue(), ^{ [me _over]; }); } break; } } return 0; } copy];
  return player_start(&_player) == 0;
}
- (void)pause { player_stop(&_player); } - (void)stop { player_stop(&_player); }
@end
NSString *const AVChannelLayoutKey = @"AVChannelLayoutKey", *const AVEncoderAudioQualityKey = @"AVEncoderQualityKey", *const AVEncoderBitDepthHintKey = @"AVEncoderBitDepthHintKey", *const AVEncoderBitRateKey = @"AVEncoderBitRateKey";
