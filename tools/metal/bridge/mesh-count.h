// mesh-count.h: an indirect mesh draw runs its own number of groups, not that of the mesh draw ahead of it. Included by metal-bridge.sh.
//
// Under Metal 4 such a draw takes over the number of the mesh draw ahead of it in the same pass, direct or not, if between the two neither the pipeline nor a value in the mesh stage's table was
// set. Nothing else that was tried helps: the pixels' table, the scissor, the depth state, the same pipeline or the same table set again. A value set again does, even the same one. And this library
// leaves out every value that the table has already. Measured on an M5 Pro with macOS 27.2.1: wrong in 30 of 30 rounds, and in none with a value set ahead of each draw. Direct mesh draws were right
// there, and so were draws with an object stage and everything under Metal 3.
//
// So one value of that table is set again ahead of every mesh draw without an object stage, for the direct ones too, because no other macOS was tried. It takes the processor 2 to 4 ns. Once a minute
// the log says how many draws would have had the number of another.
//
// WINMAC_M4_MESH_OWN_COUNT=0 (unset: on): nothing is set again, as it was, and the draws are counted all the same. For finding out what stops a GPU.
static int mc_new = 1;                                                              // the open pass is new, or has set a pipeline or a value of that table since its last mesh draw. submit_lock held, as for all here
static u64 mc_again;                                                                // indirect mesh draws that found nothing new, for the line a minute

static int mc_on(void)
{
    static int on = -1;
    if (on < 0) {
        const char *e = getenv("WINMAC_M4_MESH_OWN_COUNT");
        on = !(e && e[0] == '0');
        if (!on) fprintf(stderr, "winmac_metal: WINMAC_M4_MESH_OWN_COUNT=0: an indirect mesh draw may run the number of groups of the mesh draw ahead of it\n");
    }
    return on;
}
// Ahead of each mesh draw without an object stage. Slot 2 is where the title's arguments are, and m4_tbl_addr says what it holds.
static inline void mc_draw(id<MTL4ArgumentTable> table, int indirect) API_AVAILABLE(macos(26.0))
{
    if (indirect && !mc_new) mc_again++;
    if (mc_on()) [table setAddress:m4_tbl_addr[2][2] atIndex:2];
    mc_new = 0;
}
static void mc_report(double seconds)
{
    fprintf(stderr, "winmac_metal: in %.0f s %llu indirect mesh draws came right behind another mesh draw with nothing set in between: %s its number of groups\n", seconds, (unsigned long long)mc_again,
            mc_on() ? "without WINMAC_M4_MESH_OWN_COUNT Metal would have given them" : "Metal has given them");
    mc_again = 0;
}
