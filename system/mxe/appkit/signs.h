// The signs of messages.
#pragma once
#import <AppKit/AppKit.h>

/// A picture for one of the four letters that Carbon has for icons: 'caut',
/// 'note', 'stop', 'ques', 'fldr', 'APPL', 'docu'. nil for all others.
__attribute__((visibility("default"))) NSImage *MXESign(uint32_t letters);
