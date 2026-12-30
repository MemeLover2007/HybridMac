// SPDX-License-Identifier: GPL-3.0-or-later
// MetalFX makes the pictures in between where AMD Redstone was chosen and cannot. Its files have steps for some sizes only, and on some Mac they may not do at all. Included by metal-bridge.sh behind
// fg_turn and fg_idle, all of it under submit_lock.
//
// Without this nobody made any then: the game ran on at its real rate, the settings menu said that Redstone was on, and only the log knew better. While Redstone is still being made it says neither
// yes nor no, and nothing changes hands. Another size (the title's picture can change while it runs) is asked for anew, so Redstone gets the pictures back where it can make them.
struct rs_size { u64 format, w, h, in_w, in_h; };       // a picture: what it is kept in, shown and rendered at
enum { RS_CANNOT = 1, RS_INSTEAD = 2, RS_BACK = 8 };
static int rs_no;                                       // 0: Redstone makes them or was not chosen; RS_CANNOT: it cannot, and this Mac has nothing else; RS_INSTEAD: MetalFX makes them in its place
static struct rs_size rs_no_of;                         // the picture it refused last
static int rs_back;                                     // how often it got the pictures back. A title that goes to and fro between two sizes keeps MetalFX in the end, for every change costs a history

// What the settings say. Redstone chosen once more while MetalFX stands in for it changes nothing: the picture is the one it refused.
static void fg_choose(int kind)
{
    if (kind == 2 && rs_no == RS_INSTEAD) return;
    rs_no = 0;
    fg_turn(kind, " (the settings)", "");
}

// Whether `kind`, which makes the pictures (1 MetalFX, 2 AMD Redstone), makes this one. After a 0 the other one may have its turn from the next picture on.
static int fg_makes(int kind, struct rs_size of)
{
    if (kind == 1 && (rs_no != RS_INSTEAD || rs_back >= RS_BACK)) return 1;
    if (rs_no && !memcmp(&rs_no_of, &of, sizeof of)) return kind == 1;       // nothing about that changes while the title runs
    char why[512] = "";
    const int can = redstone_ready((MTLPixelFormat)of.format, of.w, of.h, of.in_w, of.in_h, why, sizeof why);
    if (can < 0) {
        rs_no_of = of;
        if (kind == 1) return 1;
        rs_no = mfx_fg_ok & 1 ? RS_INSTEAD : RS_CANNOT;
        if (rs_no == RS_INSTEAD) fg_turn(1, " in place of AMD Redstone: ", why);
        else fg_idle(12, why);
        return 0;
    }
    if (kind == 1) {
        if (!can) return 1;
        rs_no = 0;
        rs_back++;
        fg_turn(2, " again, which makes pictures of this size", "");
        return 0;
    }
    rs_no = 0;
    return can;
}
