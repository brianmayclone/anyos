/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#include <CoreFoundation/CFAttributedString.h>
#include <CoreFoundation/CFCharacterSet.h>
#include <CoreGraphics/CoreGraphics.h>
#define CT_EXTERN CF_EXPORT
CF_EXTERN_C_BEGIN

/* ---- Fonts */
typedef const struct __CTFont *CTFontRef;
typedef const struct __CTFontDescriptor *CTFontDescriptorRef;
typedef const struct __CTFontCollection *CTFontCollectionRef;
typedef struct __CTFontCollection *CTMutableFontCollectionRef;
typedef CF_OPTIONS(uint32_t, CTFontSymbolicTraits) {
  kCTFontTraitItalic = 1 << 0, kCTFontTraitBold = 1 << 1, kCTFontTraitExpanded = 1 << 5, kCTFontTraitCondensed = 1 << 6, kCTFontTraitMonoSpace = 1 << 10, kCTFontTraitVertical = 1 << 11, kCTFontTraitUIOptimized = 1 << 12,
  kCTFontTraitColorGlyphs = 1 << 13, kCTFontTraitComposite = 1 << 14, kCTFontTraitClassMask = 15u << 28,
  kCTFontItalicTrait = kCTFontTraitItalic, kCTFontBoldTrait = kCTFontTraitBold, kCTFontExpandedTrait = kCTFontTraitExpanded, kCTFontCondensedTrait = kCTFontTraitCondensed, kCTFontMonoSpaceTrait = kCTFontTraitMonoSpace, kCTFontColorGlyphsTrait = kCTFontTraitColorGlyphs };
typedef uint32_t CTFontStylisticClass;
typedef CF_ENUM(uint32_t, CTFontOrientation) { kCTFontOrientationDefault, kCTFontOrientationHorizontal, kCTFontOrientationVertical };
typedef CF_ENUM(uint32_t, CTFontFormat) { kCTFontFormatUnrecognized, kCTFontFormatOpenTypePostScript, kCTFontFormatOpenTypeTrueType, kCTFontFormatTrueType, kCTFontFormatPostScript, kCTFontFormatBitmap };
typedef CF_OPTIONS(CFOptionFlags, CTFontOptions) { kCTFontOptionsDefault = 0, kCTFontOptionsPreventAutoActivation = 1, kCTFontOptionsPreferSystemFont = 1 << 2 };
typedef CF_OPTIONS(uint32_t, CTFontTableOptions) { kCTFontTableOptionNoOptions = 0 };
typedef FourCharCode CTFontTableTag;
typedef CF_ENUM(uint32_t, CTFontUIFontType) {
  kCTFontUIFontNone = (uint32_t)-1, kCTFontUIFontUser = 0, kCTFontUIFontUserFixedPitch, kCTFontUIFontSystem, kCTFontUIFontEmphasizedSystem, kCTFontUIFontSmallSystem, kCTFontUIFontSmallEmphasizedSystem, kCTFontUIFontMiniSystem, kCTFontUIFontMiniEmphasizedSystem, kCTFontUIFontViews, kCTFontUIFontApplication,
  kCTFontUIFontLabel, kCTFontUIFontMenuTitle, kCTFontUIFontMenuItem, kCTFontUIFontMenuItemMark, kCTFontUIFontMenuItemCmdKey, kCTFontUIFontWindowTitle, kCTFontUIFontPushButton, kCTFontUIFontUtilityWindowTitle, kCTFontUIFontAlertHeader, kCTFontUIFontSystemDetail, kCTFontUIFontEmphasizedSystemDetail,
  kCTFontUIFontToolbar, kCTFontUIFontSmallToolbar, kCTFontUIFontMessage, kCTFontUIFontPalette, kCTFontUIFontToolTip, kCTFontUIFontControlContent };
CT_EXTERN const CFStringRef kCTFontNameAttribute, kCTFontDisplayNameAttribute, kCTFontFamilyNameAttribute, kCTFontStyleNameAttribute, kCTFontTraitsAttribute, kCTFontVariationAttribute, kCTFontSizeAttribute, kCTFontMatrixAttribute, kCTFontCascadeListAttribute, kCTFontCharacterSetAttribute, kCTFontLanguagesAttribute,
  kCTFontBaselineAdjustAttribute, kCTFontFeaturesAttribute, kCTFontFeatureSettingsAttribute, kCTFontFixedAdvanceAttribute, kCTFontOrientationAttribute, kCTFontFormatAttribute, kCTFontRegistrationScopeAttribute, kCTFontPriorityAttribute, kCTFontEnabledAttribute, kCTFontURLAttribute,
  kCTFontSymbolicTrait, kCTFontWeightTrait, kCTFontWidthTrait, kCTFontSlantTrait,
  kCTFontCopyrightNameKey, kCTFontFamilyNameKey, kCTFontSubFamilyNameKey, kCTFontStyleNameKey, kCTFontUniqueNameKey, kCTFontFullNameKey, kCTFontVersionNameKey, kCTFontPostScriptNameKey, kCTFontTrademarkNameKey, kCTFontManufacturerNameKey, kCTFontDesignerNameKey, kCTFontDescriptionNameKey, kCTFontVendorURLNameKey,
  kCTFontDesignerURLNameKey, kCTFontLicenseNameKey, kCTFontLicenseURLNameKey, kCTFontSampleTextNameKey, kCTFontPostScriptCIDNameKey,
  kCTFontVariationAxisIdentifierKey, kCTFontVariationAxisMinimumValueKey, kCTFontVariationAxisMaximumValueKey, kCTFontVariationAxisDefaultValueKey, kCTFontVariationAxisNameKey, kCTFontVariationAxisHiddenKey,
  kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue, kCTFontFeatureTypeIdentifierKey, kCTFontFeatureTypeNameKey, kCTFontFeatureTypeExclusiveKey, kCTFontFeatureTypeSelectorsKey, kCTFontFeatureSelectorIdentifierKey, kCTFontFeatureSelectorNameKey, kCTFontFeatureSelectorDefaultKey, kCTFontFeatureSelectorSettingKey;
CT_EXTERN uint32_t CTGetCoreTextVersion(void);
CT_EXTERN CFTypeID CTFontGetTypeID(void), CTFontDescriptorGetTypeID(void), CTFontCollectionGetTypeID(void);
CT_EXTERN CTFontRef CTFontCreateWithName(CFStringRef name, CGFloat size, const CGAffineTransform *m), CTFontCreateWithNameAndOptions(CFStringRef name, CGFloat size, const CGAffineTransform *m, CTFontOptions o), CTFontCreateWithFontDescriptor(CTFontDescriptorRef d, CGFloat size, const CGAffineTransform *m),
  CTFontCreateWithFontDescriptorAndOptions(CTFontDescriptorRef d, CGFloat size, const CGAffineTransform *m, CTFontOptions o), CTFontCreateUIFontForLanguage(CTFontUIFontType t, CGFloat size, CFStringRef language), CTFontCreateCopyWithAttributes(CTFontRef f, CGFloat size, const CGAffineTransform *m, CTFontDescriptorRef d),
  CTFontCreateCopyWithSymbolicTraits(CTFontRef f, CGFloat size, const CGAffineTransform *m, CTFontSymbolicTraits v, CTFontSymbolicTraits mask), CTFontCreateCopyWithFamily(CTFontRef f, CGFloat size, const CGAffineTransform *m, CFStringRef family), CTFontCreateForString(CTFontRef f, CFStringRef s, CFRange r),
  CTFontCreateWithGraphicsFont(CGFontRef g, CGFloat size, const CGAffineTransform *m, CTFontDescriptorRef d);
CT_EXTERN CTFontDescriptorRef CTFontCopyFontDescriptor(CTFontRef f);
CT_EXTERN CFTypeRef CTFontCopyAttribute(CTFontRef f, CFStringRef n);
CT_EXTERN CGFloat CTFontGetSize(CTFontRef f), CTFontGetAscent(CTFontRef f), CTFontGetDescent(CTFontRef f), CTFontGetLeading(CTFontRef f), CTFontGetUnderlinePosition(CTFontRef f), CTFontGetUnderlineThickness(CTFontRef f), CTFontGetSlantAngle(CTFontRef f), CTFontGetCapHeight(CTFontRef f), CTFontGetXHeight(CTFontRef f);
CT_EXTERN CGAffineTransform CTFontGetMatrix(CTFontRef f);
CT_EXTERN CTFontSymbolicTraits CTFontGetSymbolicTraits(CTFontRef f);
CT_EXTERN CFDictionaryRef CTFontCopyTraits(CTFontRef f), CTFontCopyVariation(CTFontRef f);
CT_EXTERN CFStringRef CTFontCopyPostScriptName(CTFontRef f), CTFontCopyFamilyName(CTFontRef f), CTFontCopyFullName(CTFontRef f), CTFontCopyDisplayName(CTFontRef f), CTFontCopyName(CTFontRef f, CFStringRef key), CTFontCopyLocalizedName(CTFontRef f, CFStringRef key, CFStringRef *language), CTFontCopyNameForGlyph(CTFontRef f, CGGlyph g);
CT_EXTERN CFCharacterSetRef CTFontCopyCharacterSet(CTFontRef f);
CT_EXTERN CFStringEncoding CTFontGetStringEncoding(CTFontRef f);
CT_EXTERN CFArrayRef CTFontCopySupportedLanguages(CTFontRef f), CTFontCopyVariationAxes(CTFontRef f), CTFontCopyFeatures(CTFontRef f), CTFontCopyFeatureSettings(CTFontRef f), CTFontCopyAvailableTables(CTFontRef f, CTFontTableOptions o), CTFontCopyDefaultCascadeListForLanguages(CTFontRef f, CFArrayRef languages);
CT_EXTERN bool CTFontGetGlyphsForCharacters(CTFontRef f, const UniChar *c, CGGlyph *g, CFIndex n);
CT_EXTERN CGGlyph CTFontGetGlyphWithName(CTFontRef f, CFStringRef n);
CT_EXTERN CFIndex CTFontGetGlyphCount(CTFontRef f);
CT_EXTERN unsigned CTFontGetUnitsPerEm(CTFontRef f);
CT_EXTERN CGRect CTFontGetBoundingBox(CTFontRef f), CTFontGetBoundingRectsForGlyphs(CTFontRef f, CTFontOrientation o, const CGGlyph *g, CGRect *r, CFIndex n), CTFontGetOpticalBoundsForGlyphs(CTFontRef f, const CGGlyph *g, CGRect *r, CFIndex n, CFOptionFlags o);
CT_EXTERN double CTFontGetAdvancesForGlyphs(CTFontRef f, CTFontOrientation o, const CGGlyph *g, CGSize *a, CFIndex n);
CT_EXTERN void CTFontGetVerticalTranslationsForGlyphs(CTFontRef f, const CGGlyph *g, CGSize *t, CFIndex n), CTFontDrawGlyphs(CTFontRef f, const CGGlyph *g, const CGPoint *at, size_t n, CGContextRef c);
CT_EXTERN CFIndex CTFontGetLigatureCaretPositions(CTFontRef f, CGGlyph g, CGFloat *at, CFIndex n);
CT_EXTERN CGPathRef CTFontCreatePathForGlyph(CTFontRef f, CGGlyph g, const CGAffineTransform *m);
CT_EXTERN CGFontRef CTFontCopyGraphicsFont(CTFontRef f, CTFontDescriptorRef *d);
CT_EXTERN CFDataRef CTFontCopyTable(CTFontRef f, CTFontTableTag t, CTFontTableOptions o);

CT_EXTERN CTFontDescriptorRef CTFontDescriptorCreateWithNameAndSize(CFStringRef name, CGFloat size), CTFontDescriptorCreateWithAttributes(CFDictionaryRef a), CTFontDescriptorCreateCopyWithAttributes(CTFontDescriptorRef d, CFDictionaryRef a), CTFontDescriptorCreateCopyWithFamily(CTFontDescriptorRef d, CFStringRef family),
  CTFontDescriptorCreateCopyWithSymbolicTraits(CTFontDescriptorRef d, CTFontSymbolicTraits v, CTFontSymbolicTraits mask), CTFontDescriptorCreateCopyWithVariation(CTFontDescriptorRef d, CFNumberRef axis, CGFloat v), CTFontDescriptorCreateMatchingFontDescriptor(CTFontDescriptorRef d, CFSetRef mandatory);
CT_EXTERN CFArrayRef CTFontDescriptorCreateMatchingFontDescriptors(CTFontDescriptorRef d, CFSetRef mandatory);
CT_EXTERN CFDictionaryRef CTFontDescriptorCopyAttributes(CTFontDescriptorRef d);
CT_EXTERN CFTypeRef CTFontDescriptorCopyAttribute(CTFontDescriptorRef d, CFStringRef n), CTFontDescriptorCopyLocalizedAttribute(CTFontDescriptorRef d, CFStringRef n, CFStringRef *language);

typedef CF_ENUM(uint32_t, CTFontManagerScope) { kCTFontManagerScopeNone, kCTFontManagerScopeProcess, kCTFontManagerScopePersistent, kCTFontManagerScopeSession, kCTFontManagerScopeUser = kCTFontManagerScopePersistent };
CT_EXTERN const CFStringRef kCTFontManagerErrorDomain, kCTFontManagerErrorFontURLsKey, kCTFontManagerRegisteredFontsChangedNotification, kCTFontCollectionRemoveDuplicatesOption;
CT_EXTERN CFArrayRef CTFontManagerCopyAvailablePostScriptNames(void), CTFontManagerCopyAvailableFontFamilyNames(void), CTFontManagerCopyAvailableFontURLs(void), CTFontManagerCreateFontDescriptorsFromURL(CFURLRef u), CTFontManagerCreateFontDescriptorsFromData(CFDataRef d);
CT_EXTERN CTFontDescriptorRef CTFontManagerCreateFontDescriptorFromData(CFDataRef d);
CT_EXTERN bool CTFontManagerRegisterFontsForURL(CFURLRef u, CTFontManagerScope s, CFErrorRef *e), CTFontManagerUnregisterFontsForURL(CFURLRef u, CTFontManagerScope s, CFErrorRef *e), CTFontManagerRegisterFontsForURLs(CFArrayRef u, CTFontManagerScope s, CFArrayRef *e), CTFontManagerRegisterGraphicsFont(CGFontRef f, CFErrorRef *e), CTFontManagerUnregisterGraphicsFont(CGFontRef f, CFErrorRef *e);
CT_EXTERN CTFontManagerScope CTFontManagerGetScopeForURL(CFURLRef u);
CT_EXTERN CTFontCollectionRef CTFontCollectionCreateFromAvailableFonts(CFDictionaryRef o), CTFontCollectionCreateWithFontDescriptors(CFArrayRef d, CFDictionaryRef o);
CT_EXTERN CFArrayRef CTFontCollectionCreateMatchingFontDescriptors(CTFontCollectionRef c);

/* ---- Paragraphs */
typedef const struct __CTParagraphStyle *CTParagraphStyleRef;
typedef const struct __CTTextTab *CTTextTabRef;
typedef CF_ENUM(uint8_t, CTTextAlignment) { kCTTextAlignmentLeft, kCTTextAlignmentRight, kCTTextAlignmentCenter, kCTTextAlignmentJustified, kCTTextAlignmentNatural, kCTLeftTextAlignment = 0, kCTRightTextAlignment, kCTCenterTextAlignment, kCTJustifiedTextAlignment, kCTNaturalTextAlignment };
typedef CF_ENUM(uint8_t, CTLineBreakMode) { kCTLineBreakByWordWrapping, kCTLineBreakByCharWrapping, kCTLineBreakByClipping, kCTLineBreakByTruncatingHead, kCTLineBreakByTruncatingTail, kCTLineBreakByTruncatingMiddle };
typedef CF_ENUM(int8_t, CTWritingDirection) { kCTWritingDirectionNatural = -1, kCTWritingDirectionLeftToRight, kCTWritingDirectionRightToLeft };
typedef CF_ENUM(uint32_t, CTParagraphStyleSpecifier) {
  kCTParagraphStyleSpecifierAlignment, kCTParagraphStyleSpecifierFirstLineHeadIndent, kCTParagraphStyleSpecifierHeadIndent, kCTParagraphStyleSpecifierTailIndent, kCTParagraphStyleSpecifierTabStops, kCTParagraphStyleSpecifierDefaultTabInterval, kCTParagraphStyleSpecifierLineBreakMode, kCTParagraphStyleSpecifierLineHeightMultiple,
  kCTParagraphStyleSpecifierMaximumLineHeight, kCTParagraphStyleSpecifierMinimumLineHeight, kCTParagraphStyleSpecifierLineSpacing, kCTParagraphStyleSpecifierParagraphSpacing, kCTParagraphStyleSpecifierParagraphSpacingBefore, kCTParagraphStyleSpecifierBaseWritingDirection, kCTParagraphStyleSpecifierMaximumLineSpacing,
  kCTParagraphStyleSpecifierMinimumLineSpacing, kCTParagraphStyleSpecifierLineSpacingAdjustment, kCTParagraphStyleSpecifierLineBoundsOptions, kCTParagraphStyleSpecifierCount };
typedef struct CTParagraphStyleSetting { CTParagraphStyleSpecifier spec; size_t valueSize; const void *value; } CTParagraphStyleSetting;
CT_EXTERN const CFStringRef kCTTabColumnTerminatorsAttributeName;
CT_EXTERN CFTypeID CTParagraphStyleGetTypeID(void), CTTextTabGetTypeID(void);
CT_EXTERN CTParagraphStyleRef CTParagraphStyleCreate(const CTParagraphStyleSetting *s, size_t n), CTParagraphStyleCreateCopy(CTParagraphStyleRef p);
CT_EXTERN bool CTParagraphStyleGetValueForSpecifier(CTParagraphStyleRef p, CTParagraphStyleSpecifier s, size_t size, void *out);
CT_EXTERN CTTextTabRef CTTextTabCreate(CTTextAlignment a, double at, CFDictionaryRef o);
CT_EXTERN CTTextAlignment CTTextTabGetAlignment(CTTextTabRef t);
CT_EXTERN double CTTextTabGetLocation(CTTextTabRef t);
CT_EXTERN CFDictionaryRef CTTextTabGetOptions(CTTextTabRef t);

/* ---- Lines */
typedef const struct __CTRun *CTRunRef;
typedef const struct __CTLine *CTLineRef;
typedef const struct __CTTypesetter *CTTypesetterRef;
typedef const struct __CTFramesetter *CTFramesetterRef;
typedef const struct __CTFrame *CTFrameRef;
typedef const struct __CTRunDelegate *CTRunDelegateRef;
typedef CF_OPTIONS(uint32_t, CTRunStatus) { kCTRunStatusNoStatus = 0, kCTRunStatusRightToLeft = 1, kCTRunStatusNonMonotonic = 2, kCTRunStatusHasNonIdentityMatrix = 4 };
typedef CF_ENUM(uint32_t, CTLineTruncationType) { kCTLineTruncationStart, kCTLineTruncationEnd, kCTLineTruncationMiddle };
typedef CF_OPTIONS(CFOptionFlags, CTLineBoundsOptions) { kCTLineBoundsExcludeTypographicLeading = 1, kCTLineBoundsExcludeTypographicShifts = 2, kCTLineBoundsUseHangingPunctuation = 4, kCTLineBoundsUseGlyphPathBounds = 8, kCTLineBoundsUseOpticalBounds = 16, kCTLineBoundsIncludeLanguageExtents = 32 };
typedef CF_OPTIONS(int32_t, CTUnderlineStyle) { kCTUnderlineStyleNone = 0, kCTUnderlineStyleSingle = 1, kCTUnderlineStyleThick = 2, kCTUnderlineStyleDouble = 9 };
typedef CF_ENUM(uint32_t, CTFrameProgression) { kCTFrameProgressionTopToBottom, kCTFrameProgressionRightToLeft, kCTFrameProgressionLeftToRight };
typedef struct { CFIndex version; void (*dealloc)(void *); CGFloat (*getAscent)(void *); CGFloat (*getDescent)(void *); CGFloat (*getWidth)(void *); } CTRunDelegateCallbacks;
enum { kCTRunDelegateVersion1 = 1, kCTRunDelegateCurrentVersion = 1 };
CT_EXTERN const CFStringRef kCTFontAttributeName, kCTForegroundColorFromContextAttributeName, kCTKernAttributeName, kCTTrackingAttributeName, kCTLigatureAttributeName, kCTForegroundColorAttributeName, kCTBackgroundColorAttributeName, kCTParagraphStyleAttributeName, kCTStrokeWidthAttributeName, kCTStrokeColorAttributeName,
  kCTUnderlineStyleAttributeName, kCTSuperscriptAttributeName, kCTUnderlineColorAttributeName, kCTVerticalFormsAttributeName, kCTHorizontalInVerticalFormsAttributeName, kCTGlyphInfoAttributeName, kCTCharacterShapeAttributeName, kCTLanguageAttributeName, kCTRunDelegateAttributeName, kCTBaselineOffsetAttributeName,
  kCTBaselineClassAttributeName, kCTBaselineInfoAttributeName, kCTBaselineReferenceInfoAttributeName, kCTWritingDirectionAttributeName, kCTRubyAnnotationAttributeName, kCTTypesetterOptionDisableBidiProcessing, kCTTypesetterOptionForcedEmbeddingLevel, kCTTypesetterOptionAllowUnboundedLayout, kCTFrameProgressionAttributeName, kCTFramePathFillRuleAttributeName, kCTFramePathWidthAttributeName, kCTFrameClippingPathsAttributeName;
CT_EXTERN CFTypeID CTRunGetTypeID(void), CTLineGetTypeID(void), CTTypesetterGetTypeID(void), CTFramesetterGetTypeID(void), CTFrameGetTypeID(void), CTRunDelegateGetTypeID(void);
CT_EXTERN CFIndex CTRunGetGlyphCount(CTRunRef r);
CT_EXTERN CFDictionaryRef CTRunGetAttributes(CTRunRef r);
CT_EXTERN CTRunStatus CTRunGetStatus(CTRunRef r);
CT_EXTERN const CGGlyph *CTRunGetGlyphsPtr(CTRunRef r);
CT_EXTERN const CGPoint *CTRunGetPositionsPtr(CTRunRef r);
CT_EXTERN const CGSize *CTRunGetAdvancesPtr(CTRunRef r);
CT_EXTERN const CFIndex *CTRunGetStringIndicesPtr(CTRunRef r);
CT_EXTERN void CTRunGetGlyphs(CTRunRef r, CFRange n, CGGlyph *out), CTRunGetPositions(CTRunRef r, CFRange n, CGPoint *out), CTRunGetAdvances(CTRunRef r, CFRange n, CGSize *out), CTRunGetStringIndices(CTRunRef r, CFRange n, CFIndex *out), CTRunDraw(CTRunRef r, CGContextRef c, CFRange n);
CT_EXTERN CFRange CTRunGetStringRange(CTRunRef r);
CT_EXTERN double CTRunGetTypographicBounds(CTRunRef r, CFRange n, CGFloat *ascent, CGFloat *descent, CGFloat *leading);
CT_EXTERN CGRect CTRunGetImageBounds(CTRunRef r, CGContextRef c, CFRange n);
CT_EXTERN CGAffineTransform CTRunGetTextMatrix(CTRunRef r);
CT_EXTERN CTRunDelegateRef CTRunDelegateCreate(const CTRunDelegateCallbacks *f, void *info);
CT_EXTERN void *CTRunDelegateGetRefCon(CTRunDelegateRef d);
CT_EXTERN CTLineRef CTLineCreateWithAttributedString(CFAttributedStringRef s), CTLineCreateTruncatedLine(CTLineRef l, double width, CTLineTruncationType t, CTLineRef token), CTLineCreateJustifiedLine(CTLineRef l, CGFloat factor, double width);
CT_EXTERN CFIndex CTLineGetGlyphCount(CTLineRef l), CTLineGetStringIndexForPosition(CTLineRef l, CGPoint p);
CT_EXTERN CFArrayRef CTLineGetGlyphRuns(CTLineRef l);
CT_EXTERN CFRange CTLineGetStringRange(CTLineRef l);
CT_EXTERN double CTLineGetPenOffsetForFlush(CTLineRef l, CGFloat factor, double width), CTLineGetTypographicBounds(CTLineRef l, CGFloat *ascent, CGFloat *descent, CGFloat *leading), CTLineGetTrailingWhitespaceWidth(CTLineRef l);
CT_EXTERN void CTLineDraw(CTLineRef l, CGContextRef c);
CT_EXTERN CGRect CTLineGetImageBounds(CTLineRef l, CGContextRef c), CTLineGetBoundsWithOptions(CTLineRef l, CTLineBoundsOptions o);
CT_EXTERN CGFloat CTLineGetOffsetForStringIndex(CTLineRef l, CFIndex i, CGFloat *second);
#if defined(__BLOCKS__)
CT_EXTERN void CTLineEnumerateCaretOffsets(CTLineRef l, void (^b)(double offset, CFIndex i, bool leading, bool *stop));
#endif
CT_EXTERN CTTypesetterRef CTTypesetterCreateWithAttributedString(CFAttributedStringRef s), CTTypesetterCreateWithAttributedStringAndOptions(CFAttributedStringRef s, CFDictionaryRef o), CTFramesetterGetTypesetter(CTFramesetterRef f);
CT_EXTERN CTLineRef CTTypesetterCreateLine(CTTypesetterRef t, CFRange r), CTTypesetterCreateLineWithOffset(CTTypesetterRef t, CFRange r, double offset);
CT_EXTERN CFIndex CTTypesetterSuggestLineBreak(CTTypesetterRef t, CFIndex from, double width), CTTypesetterSuggestLineBreakWithOffset(CTTypesetterRef t, CFIndex from, double width, double offset), CTTypesetterSuggestClusterBreak(CTTypesetterRef t, CFIndex from, double width), CTTypesetterSuggestClusterBreakWithOffset(CTTypesetterRef t, CFIndex from, double width, double offset);
CT_EXTERN CTFramesetterRef CTFramesetterCreateWithAttributedString(CFAttributedStringRef s), CTFramesetterCreateWithTypesetter(CTTypesetterRef t);
CT_EXTERN CTFrameRef CTFramesetterCreateFrame(CTFramesetterRef f, CFRange r, CGPathRef p, CFDictionaryRef a);
CT_EXTERN CGSize CTFramesetterSuggestFrameSizeWithConstraints(CTFramesetterRef f, CFRange r, CFDictionaryRef a, CGSize most, CFRange *fits);
CT_EXTERN CFRange CTFrameGetStringRange(CTFrameRef f), CTFrameGetVisibleStringRange(CTFrameRef f);
CT_EXTERN CGPathRef CTFrameGetPath(CTFrameRef f);
CT_EXTERN CFDictionaryRef CTFrameGetFrameAttributes(CTFrameRef f);
CT_EXTERN CFArrayRef CTFrameGetLines(CTFrameRef f);
CT_EXTERN void CTFrameGetLineOrigins(CTFrameRef f, CFRange r, CGPoint *out), CTFrameDraw(CTFrameRef f, CGContextRef c);
CF_EXTERN_C_END
