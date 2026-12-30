#!/bin/sh
# The photos of the photo mode (tools/metal/bridge/photo-file.h): their names, what a folder, a disk and a slow graphics chip do to them, how long the title waits,
# and the colours of the PNG. The pictures are made up, the folder is a temporary one, and there is no graphics chip and no window.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
tmp="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/winmac-photo.XXXXXX")" && pwd -P)"
trap 'chmod -R u+w "$tmp"; rm -r "$tmp"' EXIT
clang -std=gnu11 -Wall -Werror -Wno-unused-function -I"$root/tools/metal/bridge" -framework CoreGraphics -framework ImageIO -framework CoreFoundation -x c -o "$tmp/check" - <<'C'
#undef NDEBUG
#include <assert.h>
#include <dirent.h>
#include <sys/param.h>
#include <sys/mount.h>
static int full;
static int room(const char *at, struct statfs *s) { const int r = statfs(at, s); if (full) s->f_bavail = 10; return r; }
#define statfs(at, s) room(at, s)
#include "photo-file.h"
#undef statfs
#include "hdr-math.h"

static char home[PATH_MAX - 200], folder[PATH_MAX];
static int is_there(const char *name) { char p[2 * PATH_MAX]; struct stat s; snprintf(p, sizeof p, "%s/%s", folder, name); return lstat(p, &s) == 0; }
// Everything in the folder, also what Finder does not show.
static int count(void)
{
    int n = 0;
    DIR *d = opendir(folder);
    for (struct dirent *e; d && (e = readdir(d));) n += strcmp(e->d_name, ".") && strcmp(e->d_name, "..");
    if (d) closedir(d);
    return n;
}
static void to(const char *name) { snprintf(folder, sizeof folder, "%s/%s", home, name); setenv("WINMAC_PHOTOS", folder, 1); }

enum { W = 5, H = 3, ROW = 32 };        // the rows are longer than the picture
static uint8_t picture[ROW * H];
static void paint(int x, int y, int r, int g, int b) { uint8_t *p = picture + y * ROW + x * 4; p[0] = (uint8_t)b; p[1] = (uint8_t)g; p[2] = (uint8_t)r; p[3] = 7; }
static CGImageRef opened(const char *name)
{
    char p[2 * PATH_MAX];
    snprintf(p, sizeof p, "%s/%s", folder, name);
    CGDataProviderRef from = CGDataProviderCreateWithFilename(p);
    assert(from);
    CGImageSourceRef source = CGImageSourceCreateWithDataProvider(from, NULL);
    assert(source && CFEqual(CGImageSourceGetType(source), CFSTR("public.png")));
    CGImageRef image = CGImageSourceCreateImageAtIndex(source, 0, NULL);
    CFRelease(source);
    CGDataProviderRelease(from);
    assert(image && CGImageGetWidth(image) == W && CGImageGetHeight(image) == H);
    return image;
}
// The file as anybody reads it: in sRGB, without an alpha, and texel by texel what was handed over.
static void same_as_picture(const char *name)
{
    CGImageRef image = opened(name);
    CFStringRef space = CGColorSpaceCopyName(CGImageGetColorSpace(image));
    assert(space && CFEqual(space, kCGColorSpaceSRGB));
    assert(CGImageGetBitsPerComponent(image) == 8);
    const CGImageAlphaInfo alpha = CGImageGetAlphaInfo(image);
    assert(alpha == kCGImageAlphaNone || alpha == kCGImageAlphaNoneSkipLast || alpha == kCGImageAlphaNoneSkipFirst);
    uint8_t rgba[W * H * 4];
    CGContextRef into = CGBitmapContextCreate(rgba, W, H, 8, W * 4, CGImageGetColorSpace(image), kCGImageAlphaNoneSkipLast | kCGBitmapByteOrder32Big);
    CGContextDrawImage(into, CGRectMake(0, 0, W, H), image);
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        const uint8_t *is = rgba + (y * W + x) * 4, *was = picture + y * ROW + x * 4;
        assert(is[0] == was[2] && is[1] == was[1] && is[2] == was[0]);
    }
    CGContextRelease(into);
    CFRelease(space);
    CGImageRelease(image);
}

// ---- The other threads: whoever shows the pictures, and the graphics chip ---------------------------------------------------
enum how { FINE, FAILS, LATE, NEVER };
struct shows { enum how how; int after_ms; struct ph_file *late; };
static void *show(void *p)
{
    struct shows *s = p;
    usleep((useconds_t)s->after_ms * 1000);
    while (!atomic_load(&ph_wanted)) usleep(1000);
    struct ph_file *f = ph_begin();
    if (!f) return NULL;
    assert(!atomic_load(&ph_wanted) && !ph_begin());                        // no other picture takes it as well
    if (s->how == LATE) { s->late = f; return NULL; }
    if (ph_read(f, s->how == FAILS ? PH_BROKEN : PH_GOOD)) ph_store(f, picture, W, H, ROW);
    return NULL;
}
static int take(struct shows *s, char name[96], double *ms)
{
    pthread_t other;
    if (s->how != NEVER) assert(pthread_create(&other, NULL, show, s) == 0);
    const uint64_t began = ph_now();
    const int why = ph_take(name, 96);
    *ms = (double)(ph_now() - began) / 1e6;
    if (s->how != NEVER) pthread_join(other, NULL);
    return why;
}

int main(int n, char **words)
{
    assert(n == 2 && strlen(words[1]) < sizeof home);
    strcpy(home, words[1]);
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) paint(x, y, x * 50 + 5, y * 90 + 9, 255 - x * 40 - y);
    paint(0, 0, 255, 0, 0); paint(1, 0, 0, 255, 0); paint(2, 0, 0, 0, 255); paint(3, 0, 255, 255, 255); paint(4, 0, 0, 0, 0);

    // The name, by the clock of the Mac.
    char name[96], more[96];
    struct tm t = { .tm_year = 126, .tm_mon = 11, .tm_mday = 29, .tm_hour = 4, .tm_min = 50, .tm_sec = 12, .tm_isdst = -1 };
    const time_t when = mktime(&t);
    ph_name(name, sizeof name, when, 1);
    assert(!strcmp(name, "HybridMac 2026-12-29 at 04.50.12.png") && strlen(name) < 250);
    ph_name(name, sizeof name, when, 2);
    assert(!strcmp(name, "HybridMac 2026-12-29 at 04.50.12 2.png"));

    // The folder is made. A file that is there already stays as it is, also one that comes while the photo is made.
    to("Photos");
    struct ph_file *f[3];
    uint64_t bytes;
    for (int i = 0; i < 3; i++) assert((f[i] = calloc(1, sizeof **f)) && ph_open(f[i], when) == PH_GOOD);
    assert(!strcmp(f[0]->name, "HybridMac 2026-12-29 at 04.50.12.png") && !strcmp(f[2]->name, "HybridMac 2026-12-29 at 04.50.12 3.png"));
    assert(count() == 3 && !is_there(f[0]->name));                          // nobody sees a photo that is not whole
    strcpy(name, f[0]->name);
    strcpy(more, f[1]->name);
    assert(ph_write(f[0], picture, W, H, ROW, &bytes) == PH_GOOD && bytes > 60 && count() == 3);
    same_as_picture(name);
    char whole[2 * PATH_MAX], text[8] = "";
    snprintf(whole, sizeof whole, "%s/%s", folder, more);
    FILE *own = fopen(whole, "w");
    fputs("mine", own);
    fclose(own);
    assert(ph_write(f[1], picture, W, H, ROW, &bytes) == PH_NOT_ALLOWED && count() == 3);
    own = fopen(whole, "r");
    assert(fgets(text, sizeof text, own) && !strcmp(text, "mine"));
    fclose(own);
    ph_drop(f[2]);
    assert(count() == 2);
    assert((f[0] = calloc(1, sizeof **f)) && ph_open(f[0], when) == PH_GOOD && !strcmp(f[0]->name, "HybridMac 2026-12-29 at 04.50.12 3.png"));
    ph_drop(f[0]);

    // The title waits until the picture is there and hears the name of the file.
    double ms;
    to("Good");
    struct shows s = { .how = FINE, .after_ms = 30 };
    assert(take(&s, name, &ms) == PH_GOOD && ms > 20 && ms < PH_SOON && ph_ended(5000) == PH_GOOD && count() == 1);
    same_as_picture(name);
    for (int i = 0; i < 3; i++) assert(take(&s, more, &ms) == PH_GOOD);     // and as often as it likes, within one second too
    assert(ph_ended(5000) == PH_GOOD && count() == 4 && strcmp(name, more));

    // It asks with the thread that shows the pictures: none comes while it waits. It does not wait long, and the next picture is the photo.
    to("Later");
    s = (struct shows){ .how = NEVER };
    assert(take(&s, name, &ms) == PH_GOOD && ms >= PH_SOON && ms < PH_SOON + 300 && !is_there(name) && ph_ended(1) != PH_GOOD);
    s = (struct shows){ .how = FINE };
    show(&s);
    assert(ph_ended(5000) == PH_GOOD && count() == 1);
    same_as_picture(name);
    // One that got no picture at all goes when the next is taken, or with a picture that comes far too late.
    s = (struct shows){ .how = NEVER };
    assert(take(&s, name, &ms) == PH_GOOD);
    s = (struct shows){ .how = FINE, .after_ms = 30 };
    assert(take(&s, more, &ms) == PH_GOOD && ph_ended(5000) == PH_GOOD && count() == 2 && is_there(more));
    s = (struct shows){ .how = NEVER };
    assert(take(&s, name, &ms) == PH_GOOD);
    ph.file->asked -= (PH_TOO_LATE + 1) * 1000000ull;
    assert(!ph_begin() && !atomic_load(&ph_wanted) && ph_ended(1) == PH_NO_PICTURE && count() == 2);

    // Whoever presses the button again and again waits for the files, so that their pictures do not fill the memory.
    ph.writing = PH_AT_ONCE + 1;
    s = (struct shows){ .how = NEVER };
    assert(take(&s, name, &ms) == PH_BROKEN && ms >= PH_LONGEST && ms < PH_LONGEST + 300 && count() == 2);
    ph.writing = 0;

    // The graphics chip fails, or it does not come to it: the title hears so, soon enough, and nothing is left behind.
    to("Bad");
    s = (struct shows){ .how = FAILS };
    assert(take(&s, name, &ms) == PH_BROKEN && ph_ended(1) == PH_BROKEN && count() == 0);
    s = (struct shows){ .how = LATE };
    assert(take(&s, name, &ms) == PH_BROKEN && ms >= PH_LONGEST && ms < PH_LONGEST + 300);
    assert(!ph_read(s.late, PH_GOOD) && count() == 0);
    s = (struct shows){ .how = FINE };
    assert(take(&s, name, &ms) == PH_GOOD && ph_ended(5000) == PH_GOOD && count() == 1);

    // A disk without room and a folder that is not to be written to are said at once, before anybody waits.
    full = 1;
    s = (struct shows){ .how = NEVER };
    assert(take(&s, name, &ms) == PH_DISK_FULL && ms < 100 && count() == 1 && !atomic_load(&ph_wanted));
    full = 0;
    assert(ph_why(ENOSPC) == PH_DISK_FULL && ph_why(EDQUOT) == PH_DISK_FULL && ph_why(EPERM) == PH_NOT_ALLOWED);
    assert(chmod(folder, 0500) == 0);
    assert(take(&s, name, &ms) == PH_NOT_ALLOWED && ms < 100 && !atomic_load(&ph_wanted));
    to("Bad/below");
    assert(take(&s, name, &ms) == PH_NOT_ALLOWED);
    unsetenv("WINMAC_PHOTOS");
    char usual[PATH_MAX];
    assert(ph_folder(usual) && !strcmp(strrchr(usual, '/') - 9, "/Pictures/HybridMac"));

    // A picture in HDR comes from the graphics chip in 8 bits (hdr_small), by these steps of hdr-programs.h: a grey ramp in PQ stays grey, black is black, what the
    // title means as the brightest is white, and the middle tones are where they are in the usual picture: nothing gets flat.
    to("HDR");
    static struct hdr_row rows[HDR_ROWS];
    hdr_fill(rows, 203, 1000, 4, 1, 1);
    double last = -1;
    for (int i = 0; i < W * H; i++) {
        const double nits = 1000.0 * i * i / ((W * H - 1) * (W * H - 1));
        const struct hdr_row r = rows[lround(hdr_code(nits) * 1023)];
        const double l = fmin(r.light * r.sdr, 1.0), code = l <= 0.0031308 ? l * 12.92 : 1.055 * pow(l, 1 / 2.4) - 0.055;
        const int v = (int)lround(code * 255);
        assert((nits < 500 ? v > last : v >= last) && (i || v == 0) && (nits < 500) == (v < 253));
        if (nits > 0 && nits < 90) assert(fabs(code - pow(nits / 203, 1 / 2.3)) < 0.01);
        paint(i % W, i / W, v, v, v);
        last = v;
    }
    s = (struct shows){ .how = FINE };
    assert(take(&s, name, &ms) == PH_GOOD && ph_ended(5000) == PH_GOOD);
    same_as_picture(name);
    puts("photo: ok");
}
C
"$tmp/check" "$tmp" 2> "$tmp/said" || { cat "$tmp/said"; exit 1; }
# The lines the starter counts (tools/starter/kern/nachher.py), and none of them says where on this Mac a photo is.
[ "$(grep -c '^winmac_metal: photo: saved, 5x3, ' "$tmp/said")" = 8 ] || { cat "$tmp/said"; exit 1; }
if grep "$tmp" "$tmp/said"; then exit 1; fi
