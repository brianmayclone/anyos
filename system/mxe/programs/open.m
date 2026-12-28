// open: shows a page, a file or a folder. Command-line programs start it to sign
// in with the browser. The desktop chooses the application.
#import <AppKit/AppKit.h>
#include <stdio.h>
#include <string.h>

static int usage(void) {
  fprintf(stderr, "Usage: open [-R] [-g] [-n] [-u] FILE|FOLDER|URL ...\n");
  return 1;
}

static NSString *whole(NSString *path) {
  if (![path isAbsolutePath]) path = [[[NSFileManager defaultManager] currentDirectoryPath] stringByAppendingPathComponent:path];
  return [path stringByStandardizingPath];
}

static BOOL is_page(NSString *text) {
  NSString *low = [text lowercaseString];
  return [low hasPrefix:@"http://"] || [low hasPrefix:@"https://"];
}

/// Says why if it does not work.
static BOOL show(NSString *what, BOOL in_folder) {
  NSWorkspace *desktop = [NSWorkspace sharedWorkspace];
  if (!in_folder && is_page(what)) {
    NSURL *page = [NSURL URLWithString:what];
    if (page && [desktop openURL:page]) return YES;
    fprintf(stderr, "The page %s cannot be opened.\n", [what UTF8String]);
    return NO;
  }
  NSString *path = whole([what hasPrefix:@"file://"] ? [[NSURL URLWithString:what] path] : what);
  if (!path || ![[NSFileManager defaultManager] fileExistsAtPath:path]) {
    fprintf(stderr, "The file %s does not exist.\n", [path ? path : what UTF8String]);
    return NO;
  }
  // The desktop does not start programs on behalf of others.
  const BOOL program = !in_folder && [[path pathExtension] isEqual:@"app"];
  if (!program && (in_folder ? [desktop selectFile:path inFileViewerRootedAtPath:@""] : [desktop openFile:path])) return YES;
  fprintf(stderr, program ? "%s: programs cannot be started this way.\n" : "%s cannot be opened.\n", [path UTF8String]);
  return NO;
}

int main(int count, char **words) {
  @autoreleasepool {
    BOOL in_folder = NO;
    int at = 1;
    for (; at < count && words[at][0] == '-' && words[at][1]; at++) {
      if (!strcmp(words[at], "--")) { at++; break; }
      for (const char *c = words[at] + 1; *c; c++) {
        if (*c == 'R') in_folder = YES;
        else if (!strchr("gnFu", *c)) { // -a, -b, -e, -t and -W would need more than the desktop offers
          fprintf(stderr, "open: the option -%c is not supported.\n", *c);
          return usage();
        }
      }
    }
    if (at == count) return usage();
    if (![NSApplication sharedApplication]) return 1;
    int status = 0;
    for (; at < count; at++) if (!show([NSString stringWithUTF8String:words[at]], in_folder)) status = 1;
    return status;
  }
}
