// The arithmetic of HDR output (`WINMAC_HDR`, hdr.h), without a graphics chip: tools/macos/tests/hdr-math.sh checks it against the
// norms it is from. A picture of the title holds PQ codes of BT.2020 light. The window gets linear light, in which 1.0 is the Mac's own
// white and everything above it is what macOS calls headroom. All of the way from the one to the other is in one table with a row for
// every 10-bit code, so the shader does nothing but look things up, and the picture is fitted to the screen in this one place only.
#include <math.h>
#include <string.h>

enum { HDR_CODES = 1024, HDR_ROWS = HDR_CODES + 16 };  // and behind them what colours are turned by (hdr_colours), so that every table begins at 256 bytes
struct hdr_row { float light, now, sdr, none; };       // the light of a code; what it is dimmed by for the screen, and for an SDR picture

// SMPTE ST 2084 (PQ): the light in nits that a code from 0 to 1 stands for, and back.
static double hdr_nits(double code)
{
    const double p = pow(fmin(fmax(code, 0.0), 1.0), 1.0 / (2523.0 / 32.0));
    return 10000.0 * pow(fmax(p - 3424.0 / 4096.0, 0.0) / (2413.0 / 128.0 - 2392.0 / 128.0 * p), 1.0 / (2610.0 / 16384.0));
}
static double hdr_code(double nits)
{
    const double y = pow(fmin(fmax(nits, 0.0), 10000.0) / 10000.0, 2610.0 / 16384.0);
    return pow((3424.0 / 4096.0 + 2413.0 / 128.0 * y) / (1.0 + 2392.0 / 128.0 * y), 2523.0 / 32.0);
}

// ITU-R BT.2390, the reference EETF: a picture made for `peak` nits on a screen that shows `top`. Dark and middle tones stay, the
// highlights bend. A screen that shows as much as the picture was made for changes nothing, up to its own limit.
static double hdr_fitted(double nits, double peak, double top)
{
    if (top >= peak) return fmin(nits, top);
    const double whole = hdr_code(peak), most = hdr_code(top) / whole, knee = 1.5 * most - 0.5;
    const double e = fmin(hdr_code(nits) / whole, 1.0);
    if (e < knee) return nits;
    const double t = (e - knee) / (1.0 - knee), t2 = t * t, t3 = t2 * t;
    return hdr_nits(((2 * t3 - 3 * t2 + 1) * knee + (t3 - 2 * t2 + t) * (1 - knee) + (3 * t2 - 2 * t3) * most) * whole);
}

// What the title hears as the brightest the screen can show: macOS's white at `white` nits times the room the screen may give above it.
// Never more than 1000, which is what the public documentation of XDisplayTryEnableHdrMode names as the usual answer.
static double hdr_peak_for(double white, double possible) { return fmin(1000.0, floor(white * possible)); }

// How the usual picture looks here (`WINMAC_HDR_LOOK`). Its 8-bit codes go to a screen of the Mac as they are, so they are drawn by the curve
// of sRGB and in the screen's own colours. The title means them for a television: two pictures of one place, in PQ and in 8 bits, are the same
// up to about 110 nits if the 8-bit codes are 203 nits times their power of 2.3, in the colours of BT.709. So the dark tones of the one in PQ
// are darker here than anyone knows them from the usual picture, half as bright at 1 nit and less below, and its colours are paler.
// `hdr_lift` is what a tone is multiplied by to look as it does in the usual one. White and everything above it stay.
static double hdr_lift(double nits)
{
    const double x = fmax(nits, 5e-5) / 203.0;          // the light of the darkest code that is not black
    if (x >= 1.0) return 1.0;
    const double code = pow(x, 1.0 / 2.3);
    return (code <= 0.04045 ? code / 12.92 : pow((code + 0.055) / 1.055, 2.4)) / x;
}

// What colours are turned by, nine columns of three: light in BT.2020 for the usual look, the light of an 8-bit plane to BT.2020, and back. On a
// screen with the colours of Display P3 (`p3`) a plane's BT.709 numbers are P3 ones, as in the usual picture; the title's PQ light turns likewise.
static void hdr_colours(struct hdr_row *to, int look, int p3)
{
    static const float same[3][3] = { { 1, 0, 0 }, { 0, 1, 0 }, { 0, 0, 1 } },
        turned[3][3] = { { 1.226134150f, -0.041568052f, -0.022055309f }, { -0.222776861f, 1.038803231f, -0.078278042f }, { -0.003357288f, 0.002764821f, 1.100333351f } },
        from_709[3][3] = { { 0.627403896f, 0.069097289f, 0.016391439f }, { 0.329283038f, 0.919540395f, 0.088013308f }, { 0.043313066f, 0.011362316f, 0.895595253f } },
        to_709[3][3] = { { 1.660491002f, -0.124550475f, -0.018150763f }, { -0.587641139f, 1.132899897f, -0.100578898f }, { -0.072849863f, -0.008349422f, 1.118729661f } },
        from_p3[3][3] = { { 0.753833034f, 0.045743849f, -0.001210340f }, { 0.198597369f, 0.941777220f, 0.017601717f }, { 0.047569597f, 0.012478931f, 0.983608623f } },
        to_p3[3][3] = { { 1.343578253f, -0.065297453f, 0.002821787f }, { -0.282179671f, 1.075787916f, -0.019598495f }, { -0.061398582f, -0.010490463f, 1.016776707f } };
    const int turn = look && p3;
    const float (*all[3])[3] = { turn ? turned : same, turn ? from_p3 : from_709, turn ? to_p3 : to_709 };
    for (int m = 0; m < 3; m++) for (int c = 0; c < 3; c++) to[m * 3 + c] = (struct hdr_row){ all[m][c][0], all[m][c][1], all[m][c][2], 0.0f };
}

// The table for a title that heard `peak`, on a screen that now has `room` times white (1: none). `look`: as the usual picture looks.
static void hdr_fill(struct hdr_row *rows, double white, double peak, double room, int look, int p3)
{
    for (int i = 0; i < HDR_CODES; i++) {
        const double nits = hdr_nits(i / (double)(HDR_CODES - 1)), some = fmax(nits, 1e-9);
        rows[i] = (struct hdr_row){ (float)(nits / white * (look ? hdr_lift(nits) : 1.0)), (float)(hdr_fitted(some, peak, white * fmax(room, 1.0)) / some),
                                    (float)(hdr_fitted(some, peak, white) / some), 0.0f };
    }
    hdr_colours(rows + HDR_CODES, look, p3);
}

// The room the picture is fitted to follows the screen's within about a quarter of a second, so a change of brightness is no jump.
static double hdr_follow(double have, double want, double seconds)
{
    if (!(have >= 1.0)) return want;
    const double next = have + (want - have) * (1.0 - exp(-fmin(fmax(seconds, 0.0), 0.1) / 0.1));
    return fabs(next / want - 1.0) < 0.002 ? want : next;
}

// `WINMAC_HDR_SCREEN=<now>:<possible>`: a screen for tests, in multiples of white. 0 without one or for a text that is none.
static int hdr_screen_named(const char *text, double *now, double *possible)
{
    double a = 0.0, b = 0.0;
    char more;
    if (!text || sscanf(text, "%lf:%lf%c", &a, &b, &more) != 2 || !(a >= 1.0) || !(b >= a) || b > 100.0) return 0;
    *now = a;
    *possible = b;
    return 1;
}
// `WINMAC_HDR_WHITE=<nits>`: how many nits of the title are the Mac's white. 203 is the reference white of ITU-R BT.2408.
static double hdr_white_named(const char *text)
{
    const double v = text ? atof(text) : 0.0;
    return v >= 80.0 && v <= 500.0 ? v : 203.0;
}
