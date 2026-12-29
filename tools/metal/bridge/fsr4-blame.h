// fsr4-blame.h: whether FSR 4 is to blame for an order that the GPU lost, and when it comes back. Included by metal-bridge.sh behind few-marks.h.
//
// After three lost orders with FSR 4 in them, each less than ERH_FSR4_FRAMES pictures after the one before, FSR 4 was given up until the game ended, whatever the GPU had stood in. FSR 4 shares its order with the
// end of the picture, and there programs trace rays. On four Macs with an M4 Pro or M4 Max the first order that each dropout took had such programs, all 201 of them, and three of these Macs went on without FSR 4:
// MetalFX took its place, on the older queue, and the dropouts went on.
//
// With WINMAC_M4_FSR4_BLAME=1 (0 without it) a lost order counts against FSR 4 only where that can be so:
//   - The time marks (marks-after-error.h) say that the GPU stood in FSR 4: it counts, always. They say that it stood elsewhere: it does not
//   - There are no marks, or they do not say it: it counts only if no program of the order traces rays
//   - It does not count if macOS never let the order run, or if it was lost within two seconds behind another one: that is still the same dropout
// The third one that counts gives FSR 4 up, as ever. If the marks named FSR 4 for two of the three, that holds until the game ends, as ever. If not, FSR 4 comes back after ten minutes, once no order was lost for a
// minute, and from then on a single one that counts ends it for good.
//
// With ray tracing on every order with FSR 4 in it has programs that trace rays, and often the marks say nothing. If FSR 4 were to blame after all, nobody would notice. But then every dropout would take an order with
// FSR 4 in it, and that is rare: while FSR 4 was on, 3 to 5 of 58 dropouts did in the logs of five sessions. So the FB_ROW-th dropout in a row that took one counts, whatever else is in that order, and one is enough then.
//
// Nothing here runs before an order is lost, and the GPU is told nothing.
enum { FB_WITHOUT, FB_COUNTS, FB_PROVEN, FB_OTHERS };       // an order without FSR 4; it counts; it does, and the marks say so; it does not. The first two are what erh_failed was told before
#define FB_AWAY 600000000000ull                             // ns
#define FB_QUIET 60000000000ull
#define FB_SAME 2000000000ull
enum { FB_ROW = 4 };                                        // by chance that is so once in 18,000 dropouts, with 5 of 58
static _Atomic u64 fb_since;                                // when FSR 4 was given up for a while. 0: it was not
static _Atomic u64 fb_lost;                                 // when an order was last lost
static _Atomic int fb_proven, fb_back;                      // of those that count: how many the marks named; whether FSR 4 has come back once
static _Atomic int fb_row, fb_had;                          // how many dropouts in a row took an order with FSR 4 in it that had run, and whether the last one did

static int fb_on(void)
{
    static int on = -1;
    if (on < 0) { const char *e = getenv("WINMAC_M4_FSR4_BLAME"); on = e && atoi(e) > 0; }
    return on;
}
// What the marks of a lost order say: 1 the GPU stood in FSR 4, 0 it did not, -1 nobody knows. `until_s`: when the order ended, 0 if that is not known. A pass here waits for all before it, so the GPU stood in the
// first one that had not ended.
static int fb_marks(const struct m4_prof_pass *pass, int n, const u64 *ts, int marks, double until_s)
{
    int before = -1, from = -1, to = marks, there = 0;
    double longest = 50 * 24000.;                           // as m4_marken_stand looks for it
    for (int i = 0; i < marks; i++) {
        if (!m4_marke_da(ts[i])) continue;
        there++;
        if (before >= 0 && ts[i] > ts[before] && (double)(ts[i] - ts[before]) >= longest) { longest = (double)(ts[i] - ts[before]); from = before; to = i; }
        before = i;
    }
    const double rest = before < 0 ? 0 : until_s * 24000000. - (double)ts[before];
    if (rest >= longest && rest < 20 * 24000000.) { from = before; to = marks; }
    if (from < 0 && there && before + 1 < marks) { from = before; to = marks; }         // no long wait to be seen, but the marks stop
    if (from < 0) return there && there == marks ? 0 : -1;  // every pass had ended, and none of them took long
    int nothing_else = 1;
    for (int i = 0; i < n; i++) {
        const struct m4_prof_pass *const p = &pass[i];
        if ((int)p->e_idx <= from || (int)p->s_idx >= to) continue;                     // over before it, or begun behind it
        if (p->kind == 4) return nothing_else ? 1 : -1;
        // A pass of nothing but calls that memory told to do nothing has no mark at its end although it is done (m4_marken_rufe)
        if (p->kind != 1 || !p->ind_disp || p->disp | p->blas | p->tlas | p->dec | p->pos_cp | p->as_cp | p->blit | p->other) return 0;
        nothing_else = 0;
    }
    return 0;
}
static int fb_rays(int place)                               // whether a program of the order at this place in m4_cb_bb traces rays
{
    const struct op_list *const l = &op_orders[place][OP_COMPUTE];
    for (uint32_t i = 0; i < l->n && i < OP_MOST; i++) if (m4_ph_marks(l->program[i]) & PM_RAYS) return 1;
    return 0;
}
// An order was lost: what erh_failed is told about FSR 4. On a handler's thread, while the marks are still the order's own. `slot`: their place, below 0: it has none. `reason`: er_code().
static int fb_whose(int with_fsr4, u64 submission, int place, int slot, long reason, double until_s) API_AVAILABLE(macos(26.0))
{
    if (!fb_on()) return with_fsr4;
    const u64 now = now_ns(), last = atomic_load(&fb_lost);
    const int same = last && now - last < FB_SAME;          // the dropout from right before
    if (reason != 4) {
        if (!same && !atomic_exchange(&fb_had, 0)) atomic_store(&fb_row, 0);
        atomic_store(&fb_lost, now);
    }
    if (!with_fsr4) return FB_WITHOUT;
    const struct m4_prof_slot *const s = slot >= 0 && slot < M4_PROF_SLOTS ? &m4_prof_slots[slot] : NULL;
    int stood = -1;
    if (reason != 4 && s && s->heap && s->passes && s->n_ts && !s->ts_dropped && !s->pass_dropped) {
        NSData *const d = [s->heap resolveCounterRange:NSMakeRange(0, s->n_ts)];
        if (d.length >= s->n_ts * sizeof(u64)) stood = fb_marks(s->passes, (int)s->n_pass, d.bytes, (int)s->n_ts, until_s);
    }
    if (reason != 4 && stood && !atomic_exchange(&fb_had, 1)) atomic_fetch_add(&fb_row, 1);
    const int in_a_row = atomic_load(&fb_row) >= FB_ROW;
    const char *const why = reason == 4 ? "macOS never let it run" : stood == 1 ? NULL : !stood ? "the time marks say that the GPU stood elsewhere" : in_a_row ? NULL : same ? "another order was lost right before it" :
                            place >= 0 && place < OP_ORDERS && fb_rays(place) ? "it has programs that trace rays, and no time mark says where the GPU stood" : NULL;
    static _Atomic int often;
    if (atomic_fetch_add(&often, 1) < 32)
        hf_sag("[winmac-hang] order of submission %llu had FSR 4 in it. That %s: %s\n", (unsigned long long)submission, why ? "does not count against FSR 4" : "counts against FSR 4",
               why ?: stood == 1 ? "the time marks say that the GPU stood in it" : in_a_row ? "every one of the last dropouts took an order with FSR 4 in it" :
               "nothing in it traces rays, and no time mark says that the GPU stood elsewhere");
    return why ? FB_OTHERS : stood == 1 ? FB_PROVEN : FB_COUNTS;
}
static void fb_note(int first, int is) { if (first) atomic_store(&fb_proven, 0); if (is == FB_PROVEN) atomic_fetch_add(&fb_proven, 1); }
static int fb_most(void) { return atomic_load(&fb_back) || atomic_load(&fb_row) >= FB_ROW ? 1 : ERH_FSR4_ERRORS; }        // so many that count, and FSR 4 is given up
// It is given up now. Returns for how long, in words.
static const char *fb_away(void)
{
    const int for_good = !fb_on() || atomic_load(&fb_back) || atomic_load(&fb_proven) > 1;
    if (!for_good) atomic_store(&fb_since, now_ns());
    if (fb_on()) fprintf(stderr, "winmac_metal: MetalFX takes the place of FSR 4 (WINMAC_M4_FSR4_BLAME): FSR 4 %s\n", for_good ? "stays off until the game is started again" :
                         "is off for ten minutes, and it comes back once no order was lost for a minute");
    return for_good ? "stays off from now on" : "is off for ten minutes";
}
#ifdef WINMAC_HAVE_FSR4
// Once for every submission, submit_lock held.
static void fb_look(void)
{
    const u64 since = atomic_load_explicit(&fb_since, memory_order_relaxed);
    if (!since) return;
    const u64 now = now_ns();
    if (now < since + FB_AWAY || now < atomic_load(&fb_lost) + FB_QUIET) return;
    atomic_store(&fb_since, 0);
    atomic_store(&fb_back, 1);
    atomic_store(&erh_fsr4_errors, 0);
    atomic_store(&erh_fsr4_anew, 1);
    atomic_store(&fsr4_failed, 0);
    fprintf(stderr, "winmac_metal: FSR 4 is back: it was off for %llu minutes, and no order was lost in the last one. The next one that counts against it ends it until the game is started again (WINMAC_M4_FSR4_BLAME)\n",
            (unsigned long long)((now - since) / 60000000000ull));
}
#endif
