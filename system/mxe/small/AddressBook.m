// The address book of the desktop is not shown to programs yet. They are told that there is none.
#import <Foundation/Foundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kABUIDProperty, "UID") NAME(kABFirstNameProperty, "First") NAME(kABLastNameProperty, "Last") NAME(kABAddressProperty, "Address") NAME(kABEmailProperty, "Email") NAME(kABPhoneProperty, "Phone") NAME(kABOrganizationProperty, "Organization") NAME(kABTitleProperty, "Title") NAME(kABGroupNameProperty, "GroupName") NAME(kABModificationDateProperty, "Modification") NAME(kABPersonRecordType, "ABPerson") NAME(kABGroupRecordType, "ABGroup")
void *ABGetSharedAddressBook(void) { return NULL; } CFArrayRef ABCopyArrayOfAllPeople(void *b) { return NULL; } CFArrayRef ABCopyArrayOfAllGroups(void *b) { return NULL; } CFArrayRef ABGroupCopyArrayOfAllMembers(void *g) { return NULL; } CFArrayRef ABCopyArrayOfPropertiesForRecordType(void *b, CFStringRef t) { return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks); }
CFTypeRef ABRecordCopyValue(void *r, CFStringRef p) { return NULL; } CFIndex ABTypeOfProperty(void *b, CFStringRef t, CFStringRef p) { return 0; } CFStringRef ABCopyLocalizedPropertyOrLabel(CFStringRef l) { return l ? CFRetain(l) : NULL; }
CFIndex ABMultiValueCount(void *m) { return 0; } CFTypeRef ABMultiValueCopyValueAtIndex(void *m, CFIndex i) { return NULL; } CFStringRef ABMultiValueCopyLabelAtIndex(void *m, CFIndex i) { return NULL; } CFIndex ABMultiValuePropertyType(void *m) { return 0; }
NAME(kABAddressStreetKey, "Street") NAME(kABAddressCityKey, "City") NAME(kABAddressStateKey, "State") NAME(kABAddressZIPKey, "ZIP") NAME(kABAddressCountryKey, "Country") NAME(kABAddressHomeLabel, "_$!<Home>!$_") NAME(kABAddressWorkLabel, "_$!<Work>!$_")
NAME(kABPhoneHomeLabel, "_$!<Home>!$_") NAME(kABPhoneWorkLabel, "_$!<Work>!$_") NAME(kABPhoneMobileLabel, "_$!<Mobile>!$_") NAME(kABPhonePagerLabel, "_$!<Pager>!$_") NAME(kABPhoneWorkFAXLabel, "_$!<WorkFAX>!$_") NAME(kABAnniversaryLabel, "_$!<Anniversary>!$_")
NAME(kABBirthdayProperty, "Birthday") NAME(kABDepartmentProperty, "ABDepartment") NAME(kABHomePageProperty, "HomePage") NAME(kABInstantMessageProperty, "InstantMessage") NAME(kABJobTitleProperty, "JobTitle") NAME(kABNicknameProperty, "Nickname") NAME(kABNoteProperty, "Note") NAME(kABOtherDatesProperty, "ABDate") NAME(kABPersonFlags, "ABPersonFlags")
NAME(kABDatabaseChangedExternallyNotification, "ABDatabaseChangedExternallyNotification") NAME(kABInsertedRecords, "ABInsertedRecords") NAME(kABUpdatedRecords, "ABUpdatedRecords") NAME(kABDeletedRecords, "ABDeletedRecords")
// The same for programs that ask by objects.
@interface ABRecord : NSObject
@end
@implementation ABRecord
- (id)valueForProperty:(NSString *)p { return nil; } - (BOOL)setValue:(id)v forProperty:(NSString *)p { return NO; } - (NSString *)uniqueId { return nil; } - (BOOL)isReadOnly { return YES; }
@end
@interface ABPerson : ABRecord
@end
@implementation ABPerson
@end
@interface ABGroup : ABRecord
@end
@implementation ABGroup
- (NSArray *)members { return @[]; } - (NSArray *)subgroups { return @[]; } - (BOOL)addMember:(ABPerson *)p { return NO; } - (BOOL)removeMember:(ABPerson *)p { return NO; }
@end
@interface ABAddressBook : NSObject
@end
@implementation ABAddressBook
+ (ABAddressBook *)sharedAddressBook { return nil; } + (ABAddressBook *)addressBook { return nil; }
@end
