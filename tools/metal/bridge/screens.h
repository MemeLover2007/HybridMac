// screens.h: which screens this Mac has and where the game's window is, as lines of the log: once at the start, and again after a change. Included by metal-bridge.sh ahead of fit_layer_main().
//
// "Full screen does not fill my second monitor", wrote a player, and the log could not say which screens there were, on which of them the window was, or how large it was.
// Nothing here runs with a picture. macOS tells of every change, and half a second after the last one the main thread looks once. A line comes only if it reads differently than the one before.
// Of a screen it says the size, what it can show, and whether it is built in. Its name and its numbers could tell who plays, so they stay out.
struct sc_screen {
    int built_in, menu, twin;           // menu: the one with the menu bar; twin: shows the same as another
    double w, h, scale, notch;          // points, pixels a point, points beside the camera
    double least_hz, most_hz, room;     // room: how many times white it can show at most
};
struct sc_window {
    int on, title, mac_full, front, seen;       // on: which screen, from 1; 0: none
    double x, y, w, h;                          // points, from the upper left corner of its screen
    double pixels_w, pixels_h;                  // of its picture
};
enum { SC_SCREENS = 8, SC_WORDS = 1024, SC_LINES = 80 };

static void sc_add(char *s, const char *form, ...) __attribute__((format(printf, 2, 3)));
static void sc_add(char *s, const char *form, ...)
{
    const size_t at = strlen(s);
    va_list l;
    va_start(l, form);
    vsnprintf(s + at, SC_WORDS - at, form, l);
    va_end(l);
}

static void sc_screen_words(char *s, const struct sc_screen *a, int n)
{
    s[0] = 0;
    sc_add(s, "%d screen%s", n, n == 1 ? "" : "s");
    for (int i = 0; i < n; i++, a++) {
        sc_add(s, "%s %d %s%s, %.0fx%.0f points at %gx, ", i ? ";" : ":", i + 1, a->built_in ? "built-in" : "external", a->menu && n > 1 ? " with the menu bar" : "", a->w, a->h, a->scale);
        if (a->least_hz > 0 && a->least_hz < a->most_hz - 0.5) sc_add(s, "%.0f to ", a->least_hz);
        sc_add(s, "%.0f Hz, ", a->most_hz);
        if (a->room > 1.05) sc_add(s, "HDR up to %.1f times white", a->room);
        else sc_add(s, "no HDR");
        if (a->notch > 0) sc_add(s, ", %.0f points of it beside the camera", a->notch);
        if (a->twin) sc_add(s, ", shows the same as another");
    }
}

static void sc_window_words(char *s, const struct sc_window *w, const struct sc_screen *a, int n)
{
    s[0] = 0;
    if (w->on < 1 || w->on > n) sc_add(s, "window on no screen, %.0fx%.0f points", w->w, w->h);
    else {
        a += w->on - 1;
        sc_add(s, "window on screen %d, %.0fx%.0f points at %.0f,%.0f, ", w->on, w->w, w->h, w->x, w->y);
        if (w->x < 0.5 && w->y < 0.5 && w->x + w->w > a->w - 0.5 && w->y + w->h > a->h - 0.5) sc_add(s, "covers it");
        else sc_add(s, "%.0f %% of its width and %.0f %% of its height", 100 * w->w / fmax(a->w, 1), 100 * w->h / fmax(a->h, 1));
    }
    if (w->mac_full) sc_add(s, ", in the full screen of macOS");
    if (w->title) sc_add(s, ", with a title bar");
    sc_add(s, "; its picture has %.0fx%.0f pixels; %s", w->pixels_w, w->pixels_h, !w->seen ? "nothing of it can be seen" : w->front ? "in front" : "another program is in front");
}

// On the main thread, like all that asks AppKit.
static int sc_read(NSArray *screens, NSWindow *window, CGSize picture, int front, struct sc_screen *a, struct sc_window *w)
{
    int n = 0;
    *w = (struct sc_window){ .front = front, .pixels_w = picture.width, .pixels_h = picture.height };
    if (window) {
        w->w = window.frame.size.width;
        w->h = window.frame.size.height;
        w->title = (window.styleMask & NSWindowStyleMaskTitled) != 0;
        w->mac_full = (window.styleMask & NSWindowStyleMaskFullScreen) != 0;
        w->seen = (window.occlusionState & NSWindowOcclusionStateVisible) != 0;
    }
    for (NSScreen *one in screens) {
        if (n == SC_SCREENS) break;
        const CGDirectDisplayID id = [one.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        const CGRect at = one.frame;
        a[n] = (struct sc_screen){ .built_in = CGDisplayIsBuiltin(id) != 0, .menu = n == 0, .twin = CGDisplayIsInMirrorSet(id) != 0, .w = at.size.width, .h = at.size.height,
            .scale = one.backingScaleFactor, .notch = one.safeAreaInsets.top, .most_hz = (double)one.maximumFramesPerSecond, .room = one.maximumPotentialExtendedDynamicRangeColorComponentValue };
        if (one.maximumRefreshInterval > 0) a[n].least_hz = 1 / one.maximumRefreshInterval;
        n++;
        if (one != window.screen) continue;
        w->on = n;
        w->x = window.frame.origin.x - at.origin.x;
        w->y = CGRectGetMaxY(at) - CGRectGetMaxY(window.frame);        // AppKit counts from below
    }
    return n;
}

static void sc_say(const struct sc_screen *a, int n, const struct sc_window *w)
{
    static char was[2][SC_WORDS];
    static int lines;
    char now[SC_WORDS], day[32] = "";
    const time_t clock = time(NULL);
    struct tm tm;
    if (gmtime_r(&clock, &tm)) strftime(day, sizeof day, "%Y-%m-%dT%H:%M:%SZ", &tm);        // as our program writes it into this log
    for (int i = 0; i < 2; i++) {
        if (i) sc_window_words(now, w, a, n);
        else sc_screen_words(now, a, n);
        if (!strcmp(now, was[i]) || lines == SC_LINES) continue;
        memcpy(was[i], now, sizeof now);
        fprintf(stderr, "[winmac-screen] %s %s%s\n", day, now, ++lines == SC_LINES ? " (no more of these lines)" : "");
    }
}

static void sc_look_main(void)
{
    NSView *view = (__bridge NSView *)metal_view;
    struct sc_screen a[SC_SCREENS];
    struct sc_window w;
    const int n = sc_read(NSScreen.screens, [view isKindOfClass:[NSView class]] ? view.window : nil, layer.drawableSize, NSApp.active, a, &w);
    sc_say(a, n, &w);
}

// A window that is dragged larger tells of every step: only the last of them counts.
static void sc_soon_main(void)
{
    static unsigned asked;
    const unsigned mine = ++asked;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 2), dispatch_get_main_queue(), ^{ WM_X86_ORDER if (mine == asked) sc_look_main(); });
}

static void sc_watch_main(void)
{
    static int watching;
    if (watching) return;
    watching = 1;
    for (NSNotificationName name in @[ NSApplicationDidChangeScreenParametersNotification, NSWindowDidChangeScreenNotification, NSWindowDidResizeNotification, NSWindowDidMoveNotification,
                                       NSWindowDidEnterFullScreenNotification, NSWindowDidExitFullScreenNotification, NSWindowDidChangeOcclusionStateNotification,
                                       NSApplicationDidBecomeActiveNotification, NSApplicationDidResignActiveNotification ])
        [[NSNotificationCenter defaultCenter] addObserverForName:name object:nil queue:[NSOperationQueue mainQueue] usingBlock:^(NSNotification *n) { WM_X86_ORDER (void)n; sc_soon_main(); }];
    sc_soon_main();
}
