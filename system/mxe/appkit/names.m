// Names of attributes, bindings, pictures and notifications that nothing in
// AppKit uses itself. Programs compare them or hand them on.
#import "kit.h"

const CGFloat NSBlack = 0;
NAMED(NSFindPboard, "Apple CFPasteboard find")
NAMED(NSExpansionAttributeName, "NSExpansion") NAMED(NSGlyphInfoAttributeName, "NSGlyphInfo")
NAMED(NSFontFeatureSettingsAttribute, "NSCTFontFeatureSettingsAttribute")
NAMED(NSFontFeatureTypeIdentifierKey, "CTFeatureTypeIdentifier") NAMED(NSFontFeatureSelectorIdentifierKey, "CTFeatureSelectorIdentifier")

NAMED(NSAnimateBinding, "animate") NAMED(NSContentBinding, "content") NAMED(NSContentValuesBinding, "contentValues")
NAMED(NSDocumentEditedBinding, "documentEdited") NAMED(NSEditableBinding, "editable") NAMED(NSImageBinding, "image")
NAMED(NSSelectedValueBinding, "selectedValue") NAMED(NSSelectionIndexesBinding, "selectionIndexes") NAMED(NSToolTipBinding, "toolTip")
NAMED(NSContinuouslyUpdatesValueBindingOption, "NSContinuouslyUpdatesValue") NAMED(NSNullPlaceholderBindingOption, "NSNullPlaceholder")
NAMED(NSValueTransformerBindingOption, "NSValueTransformer")
NAMED(NSObservedObjectKey, "NSObservedObject") NAMED(NSObservedKeyPathKey, "NSObservedKeyPath")

NAMED(NSImageNameActionTemplate, "NSActionTemplate") NAMED(NSImageNameRefreshTemplate, "NSRefreshTemplate")
NAMED(NSImageNameStopProgressFreestandingTemplate, "NSStopProgressFreestandingTemplate")
NAMED(NSImageNameTouchBarBookmarksTemplate, "NSTouchBarBookmarksTemplate") NAMED(NSImageNameTouchBarSearchTemplate, "NSTouchBarSearchTemplate")
NAMED(NSImageNameTouchBarGoBackTemplate, "NSTouchBarGoBackTemplate") NAMED(NSImageNameTouchBarGoForwardTemplate, "NSTouchBarGoForwardTemplate")
NAMED(NSImageNameTouchBarGoUpTemplate, "NSTouchBarGoUpTemplate") NAMED(NSImageNameTouchBarGoDownTemplate, "NSTouchBarGoDownTemplate")

NAMED(NSImageNameTouchBarEnterFullScreenTemplate, "NSTouchBarEnterFullScreenTemplate") NAMED(NSImageNameTouchBarExitFullScreenTemplate, "NSTouchBarExitFullScreenTemplate")
NAMED(NSImageNameTouchBarPauseTemplate, "NSTouchBarPauseTemplate") NAMED(NSImageNameTouchBarPlayTemplate, "NSTouchBarPlayTemplate")
NAMED(NSImageNameTouchBarQuickLookTemplate, "NSTouchBarQuickLookTemplate") NAMED(NSImageNameTouchBarRecordStopTemplate, "NSTouchBarRecordStopTemplate")

NAMED(NSBackingPropertyOldScaleFactorKey, "NSBackingPropertyOldScaleFactorKey")
NAMED(NSPopUpButtonWillPopUpNotification, "NSPopUpButtonWillPopUpNotification")
NAMED(NSWindowDidMiniaturizeNotification, "NSWindowDidMiniaturizeNotification")
NAMED(NSWindowDidDeminiaturizeNotification, "NSWindowDidDeminiaturizeNotification")
NAMED(NSWindowDidUpdateNotification, "NSWindowDidUpdateNotification")
NAMED(NSWindowDidExposeNotification, "NSWindowDidExposeNotification")
NAMED(NSWorkspaceDidRenameVolumeNotification, "NSWorkspaceDidRenameVolumeNotification")
NAMED(NSWorkspaceLaunchConfigurationAppleEvent, "NSWorkspaceLaunchConfigurationAppleEvent")
NAMED(NSWorkspaceLaunchConfigurationArguments, "NSWorkspaceLaunchConfigurationArguments")

NAMED(NSAccessibilityException, "NSAccessibilityException") NAMED(NSAccessibilityLinkTextAttribute, "AXLink")
NAMED(NSAccessibilitySelectedRowsChangedNotification, "AXSelectedRowsChanged") NAMED(NSAccessibilityURLAttribute, "AXURL")

NAMED(NSAccessibilityContentListSubrole, "AXContentList")
NAMED(NSAccessibilityToggleSubrole, "AXToggle")
NAMED(NSAccessibilityLevelIndicatorRole, "AXLevelIndicator")
NAMED(NSAccessibilityPopoverRole, "AXPopover")
NAMED(NSAccessibilityMarkedMisspelledTextAttribute, "AXMarkedMisspelled")
NAMED(NSAccessibilityRowCollapsedNotification, "AXRowCollapsed")
NAMED(NSAccessibilityRowExpandedNotification, "AXRowExpanded")
NAMED(NSAccessibilityUnknownOrientationValue, "AXUnknownOrientation")
NAMED(NSDeviceIsScreen, "NSDeviceIsScreen")
NAMED(NSMarkedClauseSegmentAttributeName, "NSMarkedClauseSegment")
NAMED(NSTextInputReplacementRangeAttributeName, "NSTextInputReplacementRangeAttributeName")
NAMED(NSVerticalGlyphFormAttributeName, "CTVerticalForms")
NAMED(NSMenuDidChangeItemNotification, "NSMenuDidChangeItemNotification")
NAMED(NSMenuWillSendActionNotification, "NSMenuWillSendActionNotification")
NAMED(NSPasteboardTypePNG, "public.png")
NAMED(NSPrintPanelAccessorySummaryItemNameKey, "name")
NAMED(NSPrintPanelAccessorySummaryItemDescriptionKey, "description")
NAMED(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification")
