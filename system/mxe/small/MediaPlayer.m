// What plays, for the system to show, and the commands that it may send back.
// anyOS has no such display yet: the values are kept and no command comes.
#import <Foundation/Foundation.h>
#include <CoreGraphics/CoreGraphics.h>
#define KEY(k, v) NSString *const k = @v;
KEY(MPMediaItemPropertyTitle, "title") KEY(MPMediaItemPropertyArtist, "artist") KEY(MPMediaItemPropertyAlbumTitle, "albumTitle") KEY(MPMediaItemPropertyAlbumArtist, "albumArtist") KEY(MPMediaItemPropertyAlbumTrackNumber, "albumTrackNumber") KEY(MPMediaItemPropertyAlbumTrackCount, "albumTrackCount")
KEY(MPMediaItemPropertyArtwork, "artwork") KEY(MPMediaItemPropertyPlaybackDuration, "playbackDuration") KEY(MPMediaItemPropertyComposer, "composer") KEY(MPMediaItemPropertyGenre, "genre") KEY(MPMediaItemPropertyDiscNumber, "discNumber") KEY(MPMediaItemPropertyDiscCount, "discCount") KEY(MPMediaItemPropertyPersistentID, "persistentID") KEY(MPMediaItemPropertyMediaType, "mediaType")
KEY(MPNowPlayingInfoPropertyElapsedPlaybackTime, "MPNowPlayingInfoPropertyElapsedPlaybackTime") KEY(MPNowPlayingInfoPropertyPlaybackRate, "MPNowPlayingInfoPropertyPlaybackRate") KEY(MPNowPlayingInfoPropertyDefaultPlaybackRate, "MPNowPlayingInfoPropertyDefaultPlaybackRate") KEY(MPNowPlayingInfoPropertyPlaybackProgress, "MPNowPlayingInfoPropertyPlaybackProgress") KEY(MPNowPlayingInfoPropertyIsLiveStream, "MPNowPlayingInfoPropertyIsLiveStream")
KEY(MPNowPlayingInfoPropertyMediaType, "MPNowPlayingInfoPropertyMediaType") KEY(MPNowPlayingInfoPropertyPlaybackQueueIndex, "MPNowPlayingInfoPropertyPlaybackQueueIndex") KEY(MPNowPlayingInfoPropertyPlaybackQueueCount, "MPNowPlayingInfoPropertyPlaybackQueueCount") KEY(MPNowPlayingInfoPropertyChapterNumber, "MPNowPlayingInfoPropertyChapterNumber") KEY(MPNowPlayingInfoPropertyChapterCount, "MPNowPlayingInfoPropertyChapterCount") KEY(MPNowPlayingInfoPropertyAssetURL, "MPNowPlayingInfoPropertyAssetURL")

@interface MPNowPlayingInfoCenter : NSObject { NSDictionary *_info; NSUInteger _state; }
@end
@implementation MPNowPlayingInfoCenter
+ (id)defaultCenter { static id c; static dispatch_once_t o; dispatch_once(&o, ^{ c = [[self alloc] init]; }); return c; }
- (NSDictionary *)nowPlayingInfo { @synchronized (self) { return [[_info retain] autorelease]; } } - (void)setNowPlayingInfo:(NSDictionary *)d { @synchronized (self) { NSDictionary *n = [d copy]; [_info release]; _info = n; } } - (NSUInteger)playbackState { return _state; } - (void)setPlaybackState:(NSUInteger)s { _state = s; }
@end
@interface NSObject (MXEPictures) // NSImage
- (CGSize)size;
@end
static CGSize size_of(NSObject *i) { if ([i respondsToSelector:@selector(size)]) return [i size]; return CGSizeZero; }
@interface MPMediaItemArtwork : NSObject { CGSize _size; id (^_make)(CGSize); }
@end
@implementation MPMediaItemArtwork
- (id)initWithBoundsSize:(CGSize)s requestHandler:(id (^)(CGSize))h { if ((self = [super init])) { _size = s; _make = [h copy]; } return self; } - (id)initWithImage:(id)i { return [self initWithBoundsSize:size_of(i) requestHandler:^id(CGSize s) { return i; }]; } - (void)dealloc { [_make release]; [super dealloc]; }
- (CGRect)bounds { return (CGRect){{0, 0}, _size}; } - (id)imageWithSize:(CGSize)s { return _make ? _make(s) : nil; }
@end
@interface MPRemoteCommand : NSObject { BOOL _off; NSMutableDictionary *_own; }
@end
@implementation MPRemoteCommand
- (BOOL)isEnabled { return !_off; } - (void)setEnabled:(BOOL)y { _off = !y; } - (void)addTarget:(id)t action:(SEL)a { } - (id)addTargetWithHandler:(NSInteger (^)(id))h { return [[[NSObject alloc] init] autorelease]; } - (void)removeTarget:(id)t { } - (void)removeTarget:(id)t action:(SEL)a { } - (void)dealloc { [_own release]; [super dealloc]; }
// `preferredIntervals`, `supportedPlaybackRates` and others of single commands.
- (id)_kept:(NSString *)k { return [_own objectForKey:k]; } - (void)_keep:(id)v as:(NSString *)k { if (!_own) _own = [[NSMutableDictionary alloc] init]; if (v) [_own setObject:v forKey:k]; else [_own removeObjectForKey:k]; }
@end
#define LIST(C, get, set) @interface C : MPRemoteCommand \
@end \
@implementation C \
- (NSArray *)get { return [self _kept:@#get]; } - (void)set:(NSArray *)a { [self _keep:a as:@#get]; } \
@end
LIST(MPSkipIntervalCommand, preferredIntervals, setPreferredIntervals) LIST(MPChangePlaybackRateCommand, supportedPlaybackRates, setSupportedPlaybackRates)
@interface MPFeedbackCommand : MPRemoteCommand { BOOL _active; NSString *_title; }
@end
@implementation MPFeedbackCommand
- (BOOL)isActive { return _active; } - (void)setActive:(BOOL)y { _active = y; } - (NSString *)localizedTitle { return _title; } - (void)setLocalizedTitle:(NSString *)t { [_title autorelease]; _title = [t copy]; } - (NSString *)localizedShortTitle { return _title; } - (void)setLocalizedShortTitle:(NSString *)t { } - (void)dealloc { [_title release]; [super dealloc]; }
@end
#define PLAIN(C) @interface C : MPRemoteCommand \
@end \
@implementation C \
@end
PLAIN(MPChangePlaybackPositionCommand) PLAIN(MPRatingCommand) PLAIN(MPChangeRepeatModeCommand) PLAIN(MPChangeShuffleModeCommand)
@interface MPRemoteCommandCenter : NSObject { NSMutableDictionary *_all; }
@end
@implementation MPRemoteCommandCenter
+ (id)sharedCommandCenter { static id c; static dispatch_once_t o; dispatch_once(&o, ^{ c = [[self alloc] init]; }); return c; }
- (id)_command:(NSString *)n of:(Class)k { @synchronized (self) { if (!_all) _all = [[NSMutableDictionary alloc] init]; id c = [_all objectForKey:n]; if (!c) { c = [[[k alloc] init] autorelease]; [_all setObject:c forKey:n]; } return c; } }
#define COMMAND(n, C) - (id)n { return [self _command:@#n of:[C class]]; }
COMMAND(playCommand, MPRemoteCommand) COMMAND(pauseCommand, MPRemoteCommand) COMMAND(stopCommand, MPRemoteCommand) COMMAND(togglePlayPauseCommand, MPRemoteCommand) COMMAND(nextTrackCommand, MPRemoteCommand) COMMAND(previousTrackCommand, MPRemoteCommand) COMMAND(enableLanguageOptionCommand, MPRemoteCommand) COMMAND(disableLanguageOptionCommand, MPRemoteCommand)
COMMAND(seekForwardCommand, MPRemoteCommand) COMMAND(seekBackwardCommand, MPRemoteCommand) COMMAND(skipForwardCommand, MPSkipIntervalCommand) COMMAND(skipBackwardCommand, MPSkipIntervalCommand) COMMAND(changePlaybackRateCommand, MPChangePlaybackRateCommand) COMMAND(changePlaybackPositionCommand, MPChangePlaybackPositionCommand) COMMAND(changeRepeatModeCommand, MPChangeRepeatModeCommand) COMMAND(changeShuffleModeCommand, MPChangeShuffleModeCommand)
COMMAND(ratingCommand, MPRatingCommand) COMMAND(likeCommand, MPFeedbackCommand) COMMAND(dislikeCommand, MPFeedbackCommand) COMMAND(bookmarkCommand, MPFeedbackCommand)
@end
