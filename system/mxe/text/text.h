// Shared by the files of CoreText. The classes carry the names of AppKit, as
// their objects are used on both sides; every one of them is a CF object too.
#pragma once
#import <Foundation/Foundation.h>
#include <CoreText/CoreText.h>
#include "shape.h"

// A font inside a file.
@interface MXEFace : NSObject {
@public
  NSString *path, *family, *style, *name, *full; CGFontRef font; int index, weight, width; BOOL italic, mono, color, registered; CFCharacterSetRef characters;
}
@end
@interface NSFontDescriptor : NSObject <NSCopying, NSSecureCoding> { @public NSDictionary *_attributes; MXEFace *_face; }
@end
@interface NSFont : NSObject <NSCopying, NSSecureCoding> {
@public
  MXEFace *_face; CGFloat _size, _k, _bold; CGAffineTransform _matrix, _shape; // `_shape` adds the slant that the file lacks
  BOOL _italic, _vertical; int _weight; NSArray *_settings, *_cascade; Feature _features[16]; size_t _count; NSFontDescriptor *_descriptor;
}
@end
@interface NSTextTab : NSObject <NSCopying, NSSecureCoding> { @public CTTextAlignment _alignment; double _location; NSDictionary *_options; }
@end
@interface NSParagraphStyle : NSObject <NSCopying, NSMutableCopying, NSSecureCoding> {
@public
  CGFloat _first, _head, _tail, _interval, _multiple, _maximum, _minimum, _spacing, _after, _before, _least, _most; CTTextAlignment _alignment; CTLineBreakMode _mode; CTWritingDirection _direction; NSArray *_tabs; CFOptionFlags _bounds;
}
@end
@interface NSMutableParagraphStyle : NSParagraphStyle
@end
// The font that shows a character: `f` itself, or one that has it.
PRIVATE NSFont *font_for(NSFont *f, uint32_t c);
// Gives a class its CFTypeID.
#define CF_TYPE(Name) static CFTypeID Name##_id; CFTypeID Name##GetTypeID(void) { static dispatch_once_t o; dispatch_once(&o, ^{ static const CFRuntimeClass k = {.className = #Name}; Name##_id = _CFRuntimeRegisterClass(&k); }); return Name##_id; }
#define TYPE_ID(Name) - (CFTypeID)_cfTypeID { return Name##GetTypeID(); }
