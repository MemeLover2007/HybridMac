// The photos of the title's photo mode as files, without a graphics chip: tools/macos/tests/photo.sh checks all of this on the processor. What
// takes the picture is in photo.h.
//
// The title asks for a photo (XAppCaptureTakeScreenshot, crates/winmac-hle/src/modules/display.rs) and waits for the answer:
//   ph_take     on its thread. A file is begun first, so a folder that cannot be written to and a full disk are said to the title. Then the next
//               picture is asked for (`ph_wanted`, the one thing every present looks at) and waited for, never longer than PH_LONGEST.
//   ph_begin    on the presenting thread: this picture is the one.
//   ph_read     when its texels are here: ph_take returns, and the PNG is made and written behind the title's back.
// The folder is WINMAC_PHOTOS, which the starter sets: the game has a home folder of its own, and may write to no other place outside of it
// (tools/starter/kern/zaun.py). Without it, Pictures/HybridMac in the home folder of whoever plays.
#include <CoreGraphics/CoreGraphics.h>
#include <ImageIO/ImageIO.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <pwd.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

// What became of a photo; crates/winmac-gpu/src/photo.rs has the same numbers.
enum { PH_GOOD, PH_NO_PICTURE, PH_NOT_ALLOWED, PH_DISK_FULL, PH_BROKEN };
enum { PH_SOON = 400, PH_LONGEST = 1500, PH_TOO_LATE = 10000 };     // ms
enum { PH_LEAST_ROOM = 100 << 20, PH_AT_ONCE = 2 };                 // bytes free on the disk; so many are packed while the next is taken. One of 4K has 32 MB until then

struct ph_file {
    char folder[PATH_MAX], name[96];    // `name`: as the title hears it, and as Finder shows it
    int fd;                             // of the file while it is made, which Finder does not show: a dot before the name and ".part" behind it
    uint64_t asked;                     // ns
};

static _Atomic int ph_wanted;           // a photo waits for a picture
static struct {
    pthread_mutex_t lock;
    pthread_cond_t turn;
    enum { PH_IDLE, PH_ASKED, PH_ON_ITS_WAY } state;
    struct ph_file *file;               // of the photo asked for or on its way
    unsigned number;                    // which one that is
    int left;                           // whoever asked for it waits no more
    int why, wrote;                     // what became of the last one: whether it was taken, and whether its file was written too
    unsigned writing;                   // files that are being written
} ph = { .lock = PTHREAD_MUTEX_INITIALIZER, .turn = PTHREAD_COND_INITIALIZER };

static uint64_t ph_now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

static int ph_why(int error) { return error == ENOSPC || error == EDQUOT ? PH_DISK_FULL : PH_NOT_ALLOWED; }

static void ph_paths(const struct ph_file *f, char part[PATH_MAX], char whole[PATH_MAX])
{
    snprintf(part, PATH_MAX, "%s/.%s.part", f->folder, f->name);
    snprintf(whole, PATH_MAX, "%s/%s", f->folder, f->name);
}

static int ph_folder(char to[PATH_MAX])
{
    const char *told = getenv("WINMAC_PHOTOS");
    if (told && told[0] == '/') return snprintf(to, PATH_MAX, "%s", told) < PATH_MAX - 128;
    const struct passwd *me = getpwuid(getuid());
    return me && me->pw_dir && snprintf(to, PATH_MAX, "%s/Pictures/HybridMac", me->pw_dir) < PATH_MAX - 128;
}

// "HybridMac 2026-12-29 at 04.50.12.png", and from the second of the same second on "HybridMac 2026-12-29 at 04.50.12 2.png".
static void ph_name(char *to, size_t size, time_t when, int number)
{
    struct tm t;
    localtime_r(&when, &t);
    char day[48], more[16] = "";
    strftime(day, sizeof day, "%Y-%m-%d at %H.%M.%S", &t);
    if (number > 1) snprintf(more, sizeof more, " %d", number);
    snprintf(to, size, "HybridMac %s%s.png", day, more);
}

// Begins the file of a photo. What is there already is never touched: a name that is taken is left alone.
static int ph_open(struct ph_file *f, time_t when)
{
    f->fd = -1;
    if (!ph_folder(f->folder)) return PH_NOT_ALLOWED;
    struct stat there;
    if (mkdir(f->folder, 0755) != 0) {
        const int error = errno;
        if (stat(f->folder, &there) != 0 || !S_ISDIR(there.st_mode)) return ph_why(error);
    }
    struct statfs disk;
    if (statfs(f->folder, &disk) == 0 && (uint64_t)disk.f_bavail * disk.f_bsize < PH_LEAST_ROOM) return PH_DISK_FULL;
    for (int n = 1; n < 100; n++) {
        char part[PATH_MAX], whole[PATH_MAX];
        ph_name(f->name, sizeof f->name, when, n);
        ph_paths(f, part, whole);
        if (lstat(whole, &there) == 0) continue;
        f->fd = open(part, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0644);
        if (f->fd >= 0) return PH_GOOD;
        if (errno != EEXIST) return ph_why(errno);
    }
    return PH_NOT_ALLOWED;
}

// Nothing stays of a photo that came to nothing.
static void ph_drop(struct ph_file *f)
{
    char part[PATH_MAX], whole[PATH_MAX];
    ph_paths(f, part, whole);
    if (f->fd >= 0) { close(f->fd); unlink(part); }
    free(f);
}

// `texels`: rows of blue, green, red and a byte that says nothing, in sRGB. The PNG has the three colours, without loss.
static CFDataRef ph_png(const void *texels, size_t width, size_t height, size_t row)
{
    CFMutableDataRef png = CFDataCreateMutable(NULL, 0);
    CGColorSpaceRef srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGDataProviderRef bytes = CGDataProviderCreateWithData(NULL, texels, row * height, NULL);
    CGImageRef image = CGImageCreate(width, height, 8, 32, row, srgb, (CGBitmapInfo)kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little, bytes, NULL, false,
                                     kCGRenderingIntentDefault);
    CGImageDestinationRef to = png && image ? CGImageDestinationCreateWithData(png, CFSTR("public.png"), 1, NULL) : NULL;
    if (to) CGImageDestinationAddImage(to, image, NULL);
    const int good = to && CGImageDestinationFinalize(to);
    if (to) CFRelease(to);
    CGImageRelease(image);
    CGDataProviderRelease(bytes);
    CGColorSpaceRelease(srgb);
    if (!good && png) { CFRelease(png); png = NULL; }
    return png;
}

// Writes the file and gives it its name, in one step and only if nothing has that name. Takes `f`.
static int ph_write(struct ph_file *f, const void *texels, size_t width, size_t height, size_t row, uint64_t *bytes)
{
    CFDataRef png = ph_png(texels, width, height, row);
    char part[PATH_MAX], whole[PATH_MAX];
    ph_paths(f, part, whole);
    int why = png ? PH_GOOD : PH_BROKEN;
    const UInt8 *at = png ? CFDataGetBytePtr(png) : NULL;
    size_t left = png ? (size_t)CFDataGetLength(png) : 0;
    *bytes = left;
    while (left && why == PH_GOOD) {
        const ssize_t n = write(f->fd, at, left < 1 << 20 ? left : 1 << 20);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) why = n < 0 ? ph_why(errno) : PH_BROKEN;
        else { at += n; left -= (size_t)n; }
    }
    if (png) CFRelease(png);
    if (why == PH_GOOD && renamex_np(part, whole, RENAME_EXCL) != 0) {
        // Not every kind of disk can do that in one step.
        struct stat there;
        why = errno == ENOTSUP && lstat(whole, &there) != 0 && rename(part, whole) == 0 ? PH_GOOD : PH_NOT_ALLOWED;
    }
    if (why == PH_GOOD) { close(f->fd); free(f); } else ph_drop(f);
    return why;
}

static const char *ph_word(int why)
{
    static const char *const words[] = { "", "the game showed no picture", "the folder cannot be written to", "the disk is full", "the picture could not be read or packed" };
    return words[why];
}

// ---- One photo at a time ---------------------------------------------------------------------------------------------------
// Under ph.lock: it is over, and whoever waits hears why.
static void ph_over(int why)
{
    if (ph.state == PH_IDLE) return;
    ph.state = PH_IDLE;
    ph.file = NULL;
    ph.why = why;
    if (why) ph.wrote = why;
    atomic_store(&ph_wanted, 0);
    pthread_cond_broadcast(&ph.turn);
}

// Waits for `turn` until `end` (ns). 0: that time has come.
static int ph_wait(uint64_t end)
{
    const uint64_t now = ph_now();
    if (now >= end) return 0;
    const struct timespec rest = { (time_t)((end - now) / 1000000000ull), (long)((end - now) % 1000000000ull) };
    pthread_cond_timedwait_relative_np(&ph.turn, &ph.lock, &rest);
    return 1;
}

// The title's call. `name` gets the name of the file. If it shows no picture at all while it waits, it waits with the very thread that shows them:
// then it hears that all is well, and the next picture is the photo.
static int ph_take(char *name, size_t size)
{
    struct ph_file *f = calloc(1, sizeof *f);
    int why = f ? ph_open(f, time(NULL)) : PH_BROKEN;
    if (why != PH_GOOD) {
        fprintf(stderr, "winmac_metal: photo: none taken, %s\n", ph_word(why));
        free(f);
        return why;
    }
    const uint64_t asked = f->asked = ph_now();
    snprintf(name, size, "%s", f->name);
    pthread_mutex_lock(&ph.lock);
    if (ph.state == PH_ASKED && ph.left) { ph_drop(ph.file); ph_over(PH_NO_PICTURE); }
    while ((ph.state != PH_IDLE || ph.writing > PH_AT_ONCE) && ph_wait(asked + PH_LONGEST * 1000000ull)) {}
    if (ph.state != PH_IDLE || ph.writing > PH_AT_ONCE) {
        pthread_mutex_unlock(&ph.lock);
        ph_drop(f);
        fprintf(stderr, "winmac_metal: photo: none taken, the ones before it are not written yet\n");
        return PH_BROKEN;
    }
    const unsigned mine = ++ph.number;
    ph.state = PH_ASKED;
    ph.file = f;
    ph.left = 0;
    atomic_store(&ph_wanted, 1);
    while (ph.state != PH_IDLE && ph.number == mine && ph_wait(asked + (ph.state == PH_ASKED ? PH_SOON : PH_LONGEST) * 1000000ull)) {}
    const int over = ph.state == PH_IDLE || ph.number != mine, next = !over && ph.state == PH_ASKED;
    if (over) why = ph.why;
    else if (next) ph.left = 1;
    else { why = PH_BROKEN; ph_over(why); }         // the graphics chip does not get to it. Its file goes when the picture comes after all (ph_read)
    pthread_mutex_unlock(&ph.lock);
    if (next) fprintf(stderr, "winmac_metal: photo: no picture in %d ms, so it is of the next one\n", PH_SOON);
    else fprintf(stderr, "winmac_metal: photo: the game waited %.0f ms%s%s\n", (double)(ph_now() - asked) / 1e6, why ? ", none taken, " : "", ph_word(why));
    return why;
}

// The presenting thread has a picture and `ph_wanted` is set: NULL if it is not needed after all.
static struct ph_file *ph_begin(void)
{
    pthread_mutex_lock(&ph.lock);
    struct ph_file *f = ph.state == PH_ASKED ? ph.file : NULL;
    if (f && ph_now() - f->asked > PH_TOO_LATE * 1000000ull) { ph_drop(f); ph_over(PH_NO_PICTURE); f = NULL; }
    if (f) ph.state = PH_ON_ITS_WAY;
    atomic_store(&ph_wanted, 0);
    pthread_mutex_unlock(&ph.lock);
    return f;
}

// The texels are here (`why` 0) or will not come. 1: they are to be written now, with ph_store. Else the photo is over and `f` is gone.
static int ph_read(struct ph_file *f, int why)
{
    pthread_mutex_lock(&ph.lock);
    const int waited = ph.state == PH_ON_ITS_WAY && ph.file == f, go = waited && why == PH_GOOD;
    if (go) ph.writing++;
    if (waited) ph_over(why);
    pthread_mutex_unlock(&ph.lock);
    if (!go) ph_drop(f);
    return go;
}

static void ph_store(struct ph_file *f, const void *texels, size_t width, size_t height, size_t row)
{
    const uint64_t began = ph_now();
    uint64_t bytes = 0;
    const int why = ph_write(f, texels, width, height, row, &bytes);
    if (why) fprintf(stderr, "winmac_metal: photo: not saved, %s\n", ph_word(why));
    else fprintf(stderr, "winmac_metal: photo: saved, %zux%zu, %.1f MB, in %.0f ms\n", width, height, (double)bytes / 1e6, (double)(ph_now() - began) / 1e6);
    pthread_mutex_lock(&ph.lock);
    ph.writing--;
    ph.wrote = why;
    pthread_cond_broadcast(&ph.turn);
    pthread_mutex_unlock(&ph.lock);
}

// What became of the last photo, once its file is written or it came to nothing. Waits at most `ms`.
static int ph_ended(unsigned ms)
{
    const uint64_t end = ph_now() + ms * 1000000ull;
    pthread_mutex_lock(&ph.lock);
    while ((ph.state != PH_IDLE || ph.writing) && ph_wait(end)) {}
    const int why = ph.state != PH_IDLE || ph.writing ? PH_BROKEN : ph.wrote;
    pthread_mutex_unlock(&ph.lock);
    return why;
}
