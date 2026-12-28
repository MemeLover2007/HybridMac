// compute-tuning.h: what Metal is told about the title's compute programs, from macOS 27 on. Included by metal-bridge.sh.
//
// Two switches for finding out what stops a GPU. The original WinMac sets both for every compute program of the title. Without them the pipelines are made as ever, and Metal decides.
//
// WINMAC_METAL_FWD_PROGRESS=1|2: how much the threads of a program wait for each other, as in a loop that waits for a lock (MTLForwardProgressUsage): 1 weak, 2 often, so that every
// SIMD group has to get its turn. It belongs to the finished pipeline and not to its code: the prepared pipelines fit with every value.
// WINMAC_METAL_CONTENTION_RELIEF=1: the compiler puts no pauses of its own into loops in which many threads fight for the same place (MTLContentionRelief, none). That is another compile:
// each compute program is built once more when it is first used, and has its own place in the prepared pipelines beside the other.
//
// The log says once what the first program got, and again for the first one that got something else. So it also says what Metal chooses by itself.
static int tune_progress, tune_relief;              // what is asked for, 0: nothing

static int tune_asked(const char *name, int most, const char *setter)
{
    const char *e = getenv(name);
    if (!e || !e[0] || !strcmp(e, "0")) return 0;
    if (e[1] || e[0] < '1' || e[0] > '0' + most) {
        fprintf(stderr, "winmac_metal: %s=%s is not known, Metal decides\n", name, e);
        return 0;
    }
    // By its name: a Mac may build this with an SDK from before macOS 27.
    if (![[MTLComputePipelineDescriptor new] respondsToSelector:sel_registerName(setter)]) {
        fprintf(stderr, "winmac_metal: %s=%s needs macOS 27, it does nothing here\n", name, e);
        return 0;
    }
    return e[0] - '0';
}

static int tune_on(void)
{
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        tune_progress = tune_asked("WINMAC_METAL_FWD_PROGRESS", 2, "setForwardProgressUsage:");
        tune_relief = tune_asked("WINMAC_METAL_CONTENTION_RELIEF", 1, "setContentionRelief:");
    });
    return tune_progress || tune_relief;
}

static void tune_set(MTLComputePipelineDescriptor *d)
{
    if (!tune_on()) return;
    if (tune_progress) [d setValue:@(tune_progress) forKey:@"forwardProgressUsage"];
    if (tune_relief) [d setValue:@(tune_relief) forKey:@"contentionRelief"];
}

// `program`: the title's, 0 if nobody knows it.
static void tune_say(id<MTLComputePipelineState> pipeline, u64 program)
{
    static const char *const word[4] = {"automatic", "weak", "SIMD groups in parallel", "unknown"};
    static _Atomic unsigned said;
    if (![pipeline respondsToSelector:sel_registerName("forwardProgressUsage")]) return;
    const int got = [[(NSObject *)pipeline valueForKey:@"forwardProgressUsage"] intValue] & 3;
    if (atomic_fetch_or(&said, 1u << got) >> got & 1) return;
    fprintf(stderr, "winmac_metal: compute program %016llx: forward progress %d (%s), %s%s\n", program, got, word[got],
            tune_progress ? "as WINMAC_METAL_FWD_PROGRESS says" : "Metal's own choice", tune_relief ? "; built without contention relief" : "");
}
