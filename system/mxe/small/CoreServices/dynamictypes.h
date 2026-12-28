// Names for types that nobody has declared. They hold their tag, so that it can be found again.
#pragma once
#import <Foundation/Foundation.h>

// A new object. The kind is one of the tag classes.
NSString *dynamic_type(NSString *kind, NSString *tag);
// The tag if the name was made for this kind of tag, otherwise nil.
NSString *dynamic_tag(NSString *name, NSString *kind);
