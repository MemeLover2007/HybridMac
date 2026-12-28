#!/bin/sh
# The lines about the Mac's screens and the game's window (tools/metal/bridge/screens.h): its own text with made-up screens and a made-up window.
# No real screen is asked for anything, and no window opens.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/winmac-screens.XXXXXX")"
trap 'rm -f "$tmp/check.m" "$tmp/check"; rmdir "$tmp"' EXIT

{
    cat <<'OBJC'
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <assert.h>
#include <math.h>
#include <time.h>
#define WM_X86_ORDER
static int built_in(CGDirectDisplayID id) { return id == 7; }
static int twin(CGDirectDisplayID id) { return id == 9; }
#define CGDisplayIsBuiltin built_in
#define CGDisplayIsInMirrorSet twin
@interface Screen : NSObject
@property NSRect frame;
@property CGFloat backingScaleFactor, maximumPotentialExtendedDynamicRangeColorComponentValue;
@property NSInteger maximumFramesPerSecond;
@property NSTimeInterval maximumRefreshInterval;
@property NSEdgeInsets safeAreaInsets;
@property NSDictionary *deviceDescription;
@property (class) NSArray<Screen *> *screens;
@end
static NSArray<Screen *> *all;
@implementation Screen
+ (NSArray<Screen *> *)screens { return all; }
+ (void)setScreens:(NSArray<Screen *> *)to { all = to; }
- (NSString *)localizedName { assert(!"the name of a screen is nobody's business"); return nil; }
@end
@interface Window : NSObject
@property NSRect frame;
@property NSWindowStyleMask styleMask;
@property NSWindowOcclusionState occlusionState;
@property Screen *screen;
- (NSString *)title;
@end
@implementation Window
- (NSString *)title { assert(!"the title of a window is nobody's business"); return nil; }
@end
@interface View : NSObject
@property Window *window;
@end
@implementation View
@end
@interface Layer : NSObject
@property CGSize drawableSize;
@end
@implementation Layer
@end
@interface App : NSObject
@property BOOL active;
@end
@implementation App
@end
#define NSScreen Screen
#define NSWindow Window
#define NSView View
#undef NSApp
#define NSApp app
static App *app;
static Layer *layer;
static void *metal_view;
static char said[1 << 16];
static int say(FILE *to, const char *form, ...) __attribute__((format(printf, 2, 3)));
static int say(FILE *to, const char *form, ...)
{
    va_list l;
    va_start(l, form);
    const size_t at = strlen(said);
    const int n = vsnprintf(said + at, sizeof said - at, form, l);
    va_end(l);
    (void)to;
    return n;
}
#define fprintf say
OBJC
    cat "$root/tools/metal/bridge/screens.h"
    cat <<'OBJC'
#undef fprintf
static Screen *screen(unsigned number, CGRect frame, double scale, long hz, double slowest, double room, double notch)
{
    Screen *const s = [Screen new];
    s.deviceDescription = @{ @"NSScreenNumber": @(number) };
    s.frame = frame;
    s.backingScaleFactor = scale;
    s.maximumFramesPerSecond = hz;
    s.maximumRefreshInterval = slowest > 0 ? 1 / slowest : 0;
    s.maximumPotentialExtendedDynamicRangeColorComponentValue = room;
    s.safeAreaInsets = NSEdgeInsetsMake(notch, 0, 0, 0);
    return s;
}
// What was written since the last time, each line checked for its clock and without it.
static NSString *heard(void)
{
    NSMutableArray *const lines = [NSMutableArray new];
    for (NSString *line in [@(said) componentsSeparatedByString:@"\n"]) if (line.length) {
        assert([line rangeOfString:@"^\\[winmac-screen\\] 20\\d\\d-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\dZ " options:NSRegularExpressionSearch].location == 0);
        [lines addObject:[line substringFromIndex:37]];
    }
    said[0] = 0;
    return [lines componentsJoinedByString:@"\n"];
}
static void is(NSString *what, NSString *should)
{
    if ([what isEqualToString:should]) return;
    printf("is:     %s\nshould: %s\n", what.UTF8String, should.UTF8String);
    exit(1);
}
static void wait_for(double seconds) { CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, false); }
static void tell(NSNotificationName what) { [[NSNotificationCenter defaultCenter] postNotificationName:what object:nil]; }

int main(void)
{
    @autoreleasepool {
        app = [App new];
        layer = [Layer new];
        View *const view = [View new];
        metal_view = (__bridge void *)view;
        // A MacBook with a monitor on its right that is a little higher, and the window over the whole monitor.
        Screen *const mac = screen(7, CGRectMake(0, 0, 1512, 982), 2, 120, 24, 16, 32), *const wide = screen(8, CGRectMake(1512, -200, 2560, 1440), 1, 60, 60, 1, 0);
        all = @[ mac, wide ];
        // Nothing yet: neither view nor window. That must not stop anybody.
        sc_look_main();
        is(heard(), @"2 screens: 1 built-in with the menu bar, 1512x982 points at 2x, 24 to 120 Hz, HDR up to 16.0 times white, 32 points of it beside the camera; "
                     "2 external, 2560x1440 points at 1x, 60 Hz, no HDR\nwindow on no screen, 0x0 points; its picture has 0x0 pixels; nothing of it can be seen");
        Window *const window = [Window new];
        view.window = window;
        window.screen = wide;
        window.frame = wide.frame;
        window.occlusionState = NSWindowOcclusionStateVisible;
        layer.drawableSize = CGSizeMake(2560, 1440);
        app.active = YES;
        sc_look_main();
        is(heard(), @"window on screen 2, 2560x1440 points at 0,0, covers it; its picture has 2560x1440 pixels; in front");
        sc_look_main();
        is(heard(), @"");

        // Watching: one line for a window that is pulled larger in many steps, and nothing for what changes nothing.
        sc_watch_main();
        sc_watch_main();
        wait_for(0.7);
        is(heard(), @"");
        window.styleMask = NSWindowStyleMaskTitled | NSWindowStyleMaskResizable;
        for (int i = 0; i < 20; i++) {
            window.frame = CGRectMake(1512 + 100, 200, 900 + 20 * i, 600 + 6 * i);
            tell(NSWindowDidResizeNotification);
            wait_for(0.01);
        }
        is(heard(), @"");
        wait_for(0.7);
        is(heard(), @"window on screen 2, 1280x714 points at 100,326, 50 % of its width and 50 % of its height, with a title bar; its picture has 2560x1440 pixels; in front");
        // To the other program and back; over to the Mac's own screen, in the full screen of macOS; and the monitor goes.
        app.active = NO;
        tell(NSApplicationDidResignActiveNotification);
        wait_for(0.7);
        is(heard(), @"window on screen 2, 1280x714 points at 100,326, 50 % of its width and 50 % of its height, with a title bar; its picture has 2560x1440 pixels; another program is in front");
        app.active = YES;
        window.styleMask |= NSWindowStyleMaskFullScreen;
        window.screen = mac;
        window.frame = CGRectMake(0, 0, 1512, 950);
        tell(NSWindowDidChangeScreenNotification);
        wait_for(0.7);
        is(heard(), @"window on screen 1, 1512x950 points at 0,32, 100 % of its width and 97 % of its height, in the full screen of macOS, with a title bar; its picture has 2560x1440 pixels; in front");
        all = @[ mac ];
        tell(NSApplicationDidChangeScreenParametersNotification);
        wait_for(0.7);
        is(heard(), @"1 screen: 1 built-in, 1512x982 points at 2x, 24 to 120 Hz, HDR up to 16.0 times white, 32 points of it beside the camera");
        // A picture on two screens at once, and more screens than there is room for.
        all = @[ screen(9, CGRectMake(0, 0, 1920, 1080), 1, 60, 0, 2, 0), mac, mac, mac, mac, mac, mac, mac, mac, mac ];
        tell(NSApplicationDidChangeScreenParametersNotification);
        wait_for(0.7);
        NSString *const many = heard();
        assert([many hasPrefix:@"8 screens: 1 external with the menu bar, 1920x1080 points at 1x, 60 Hz, HDR up to 2.0 times white, shows the same as another; 2 built-in, "]);

        // Somebody who plays with the window for hours does not fill the log.
        int lines = 0;
        for (int i = 0; i < 200; i++) {
            window.frame = CGRectMake(i, 0, 100, 100);
            sc_look_main();
            lines += heard().length > 0;
        }
        assert(lines + 9 == SC_LINES);
    }
    puts("the log knows the screens and the window: good");
    return 0;
}
OBJC
} > "$tmp/check.m"
xcrun clang -fobjc-arc -O1 -Wall -Wextra -Werror -Wno-unused-function -fsanitize=address,undefined -mmacosx-version-min=14.0 -framework AppKit -framework QuartzCore "$tmp/check.m" -o "$tmp/check"
"$tmp/check"
