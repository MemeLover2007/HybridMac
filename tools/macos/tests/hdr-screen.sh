#!/bin/sh
# Which screen decides on HDR (tools/metal/bridge/hdr.h, hdr_screen_of): made-up screens and windows, nothing is opened.
set -eu
cd "$(dirname "$0")/../../.."
check=$(mktemp "${TMPDIR:-/tmp}/winmac-hdr-screen.XXXXXX")
trap 'rm -f "$check"' EXIT
{
cat <<'C'
#undef NDEBUG
#include <assert.h>
#import <Foundation/Foundation.h>
@interface Screen : NSObject
@property (class) NSArray *screens;
@property (class) Screen *mainScreen;
@end
@implementation Screen
static NSArray *all;
static Screen *keyboard;
+ (NSArray *)screens { return all; }
+ (void)setScreens:(NSArray *)to { all = to; }
+ (Screen *)mainScreen { return keyboard; }
+ (void)setMainScreen:(Screen *)to { keyboard = to; }
@end
@interface Window : NSObject
@property Screen *screen;
@end
@implementation Window
@end
#define NSScreen Screen
#define NSWindow Window
C
grep '^static NSScreen \*hdr_screen_of' tools/metal/bridge/hdr.h
cat <<'C'
int main(void)
{
    @autoreleasepool {
        Screen *const built_in = [Screen new], *const beside = [Screen new];
        Screen.screens = @[ built_in, beside ];
        Screen.mainScreen = beside;                     // the Terminal is open there
        assert(hdr_screen_of(nil) == built_in);         // the game has no window yet
        Window *const window = [Window new];
        assert(hdr_screen_of(window) == built_in);      // it has one, but not on a screen
        window.screen = beside;
        assert(hdr_screen_of(window) == beside);        // somebody moved it
        Screen.screens = @[];
        assert(!hdr_screen_of(nil));
    }
    return 0;
}
C
} | clang -x objective-c -fobjc-arc -Wall -Werror -framework Foundation -o "$check" -
"$check"
! grep -q 'NSScreen\.mainScreen' tools/metal/bridge/hdr.h
echo "hdr-screen: ok"
