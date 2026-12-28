// marks-after-error.h: once the GPU has lost an order and the game goes on, every pass gets a time mark at its begin and at its end. Included by metal-bridge.sh behind m4_pass_profile_on().
//
// The log of a hang says which order hung, not where in it. With the marks it does, but they cost some time in every frame, so they are off, and none of the reports of a hang had them: nobody turns
// something on for a hang that has not come yet. A GPU that has hung once is likely to do it again in the same session, though, and often within seconds. So the first one turns them on, and the next one
// says its place. They are those of WINMAC_M4_PASS_PROFILE=1: one for a pass and none inside it. 2 and 3 part the passes, and that alone can change what hangs.
//
// WINMAC_M4_MARKS_AFTER_ERROR=<minutes>, 10 without it, 0: never. So long after the last error they end. Where WINMAC_M4_PASS_PROFILE is set already, that holds and nothing here runs.
enum { M4_PROF_OFF = -3 };                          // the place for time marks of an order that was to have none (-1, -2: it was to, m4_prof_acquire)
static int mk_minutes(void)
{
    static int n = -1;
    if (n < 0) { const char *e = getenv("WINMAC_M4_MARKS_AFTER_ERROR"); n = e && e[0] ? atoi(e) : 10; n = n < 0 ? 0 : n > 1440 ? 1440 : n; }
    return n;
}
static _Atomic u64 mk_error;                        // the submission that was lost + 1, until the next one has taken note of it
static u64 mk_until;                                // submit_lock held. 0: off
static int mk_none;                                 // the same. There are no marks to be had on this Mac
// On a handler's thread.
static void mk_lost(u64 submission) { atomic_store_explicit(&mk_error, submission + 1, memory_order_relaxed); }
// How the passes of the submission that is being made are measured, as WINMAC_M4_PASS_PROFILE says it. submit_lock held.
static int mk_now(u64 now)
{
    const int set = m4_pass_profile_on();
    if (set || mk_none || !mk_minutes()) return set;
    if (!mk_until && !atomic_load_explicit(&mk_error, memory_order_relaxed)) return 0;
    const u64 lost = atomic_exchange_explicit(&mk_error, 0, memory_order_relaxed);
    if (lost) {
        if (!mk_until) fprintf(stderr, "winmac_metal: submission %llu was lost: from here on every pass gets a time mark at its begin and at its end, so that the next error can say where it was. They cost some "
                                       "time, so they end %d minutes after the last error (WINMAC_M4_MARKS_AFTER_ERROR)\n", (unsigned long long)(lost - 1), mk_minutes());
        mk_until = now + (u64)mk_minutes() * 60000000000ull;
    } else if (now >= mk_until) {
        mk_until = 0;
        fprintf(stderr, "winmac_metal: %d minutes without another error: the passes get no more time marks (WINMAC_M4_MARKS_AFTER_ERROR)\n", mk_minutes());
    }
    return mk_until != 0;
}
// Metal gave out no memory for them. submit_lock held.
static void mk_without(void)
{
    mk_none = 1;
    mk_until = 0;
    fprintf(stderr, "winmac_metal: there is no memory for time marks to be had, so the passes get none, and nobody asks again (WINMAC_M4_MARKS_AFTER_ERROR)\n");
}
