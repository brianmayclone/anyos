// Names that programs look up and MXE itself does not use.
#import <Foundation/Foundation.h>
#define NAME(k, v) NSString *const k = @v;
NAME(NSApplicationDidHideNotification, "NSApplicationDidHideNotification")
NAME(NSApplicationDidUnhideNotification, "NSApplicationDidUnhideNotification")
NAME(NSDeviceResolution, "NSDeviceResolution")
NAME(NSFontWeightTrait, "NSCTFontWeightTrait")
NAME(NSFontWidthTrait, "NSCTFontProportionTrait")
NAME(NSPICTPboardType, "Apple PICT pasteboard type")
NAME(NSPrintSavePath, "NSSavePath")
NAME(NSWorkspaceSessionDidBecomeActiveNotification, "NSWorkspaceSessionDidBecomeActiveNotification")

// Input methods belong to the desktop, there is no manager to talk to.
@interface NSInputManager : NSObject
@end
@implementation NSInputManager
+ (NSInputManager *)currentInputManager { return nil; }
@end
NAME(NSImageCompressionFactor, "NSImageCompressionFactor") NAME(NSFontSymbolicTrait, "NSCTFontSymbolicTrait") NAME(NSMenuDidEndTrackingNotification, "NSMenuDidEndTrackingNotification") NAME(NSScreenColorSpaceDidChangeNotification, "NSScreenColorSpaceDidChangeNotification")
NAME(NSWritingDirectionAttributeName, "NSWritingDirection") NAME(NSTouchBarItemIdentifierCandidateList, "NSTouchBarItemIdentifierCandidateList")
