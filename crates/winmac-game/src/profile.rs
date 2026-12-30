//! The sections of a title profile (`winmac_core::profile`): what each
//! subsystem reads from the user's file as its table.
//!
//! Where a section names a function or a global it gives its name in the
//! profile's `[functions]` or `[globals]`, which carry the offsets (and a
//! replaced function's first instructions), so that the profile's own checks
//! cover them. The recording threads' tables carry their offsets inline:
//! every byte they would change is compared before any is (`apps/winmac`
//! `subrender.rs`).
//!
//! A `u64` that TOML cannot hold as an integer is a hex string.

use serde::{Deserialize, Serialize};

/// Bytes of the title's code at an offset: what is there before a patch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Code {
    pub rva: u32,
    pub bytes: Vec<u8>,
}

/// `[bvh]`: the ray-tracing structures' memory (`WINMAC_METAL_RT_FREE`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bvh {
    /// Functions detoured (with entries).
    pub alloc: String,
    pub free: String,
    /// Globals: the structure arena and the failed allocations' counter.
    pub arena: String,
    pub alloc_fail: Option<String>,
}

/// `[pager]`: the streaming pager replaced by the layer's allocator
/// (`WINMAC_PAGER_ARENA`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pager {
    /// Functions replaced whole (with entries).
    pub init: String,
    pub alloc_map: String,
    pub free_map: String,
    pub span_encode: String,
    pub readback_dest: String,
    /// Functions the replacements call.
    pub substitute: String,
    pub blocks: String,
    pub bits: String,
    pub getter: String,
    pub set_getter: String,
    pub copy_wanted: String,
    pub new16: String,
    pub plain_size: String,
    pub lock_fn: String,
    pub unlock_fn: String,
    /// Globals.
    pub lock: String,
    pub used: String,
    pub budget: String,
    pub starved: String,
    pub peak: String,
    pub categories: String,
    pub prereserved: String,
    pub prereserved_size: String,
    pub window_a: String,
    pub window_size: String,
    pub window_b: String,
}

/// Structs whose every field names a function or a global.
macro_rules! names {
    ($(#[$meta:meta])* $name:ident { $($field:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $(pub $field: String,)*
        }
    };
}

names! {
    /// `[mips.calls]`: the title functions the mip streaming's replacements
    /// call (`winmac_game::mips::Calls`).
    MipsCalls {
        pool_release, round_size, file_offset, file_object, read, issued_seq, create_texture, name_hash,
        take_storage, release_ref, set_min_mip, slot_set_min_mip, level_bytes, requested_bytes, push_free,
        d3d_desc, view_alloc, create_srv, view_desc, create_placed_srv, publish_record, dict_ready,
        texture_by_hash, readback_item, item_free_dest, item_free, bits_per_element, linear_offset, tls_init,
        place_base, needs_state_track, alloc_state_track, plain_size, create_resource, view_init,
        view_params_clamp, cpu_address_of, release_parts, readback_sync_level, new16, item_free_source,
        array_reserve, row_pitch, slice_pitch, level_extent, level_depth, archetype_drawable, alloc_aligned, free,
    }
}

names! {
    /// `[mips.globals]`: the title's globals they use
    /// (`winmac_game::mips::Globals` but for `readback_hash`, a value).
    MipsGlobals {
        classes, slots, jobs_pending, jobs_reading, jobs_reading_tail, tracked, readback_done, readback_dict,
        readback_texture, readback_item, readback_table, tls_index, loaded_vtable, view_params_all, virtual_free,
        view_layouts, layout_vtable, default_view, files,
    }
}

/// `[mips]`: the mip streaming replaced (`WINMAC_MIPS_ON_CARD`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mips {
    /// Functions replaced whole (with entries): the streamed mips' stage.
    pub residency_update: String,
    pub release_levels: String,
    pub release_ready: String,
    pub drop_ready: String,
    pub swap_in: String,
    pub slot_free_memory: String,
    pub gpu_address: String,
    pub write_view: String,
    pub rewrite_view: String,
    pub readback_once: String,
    /// The loaded textures' stage.
    pub init_loaded: String,
    pub release: String,
    pub bc_level0: String,
    pub wind_levels: String,
    pub rows_from_memory: String,
    pub fills: Vec<ViewFill>,
    pub ramp_address: Code,
    pub ramp_layout: Code,
    /// The name hash the readback finds its texture by, hex.
    pub readback_hash: String,
    pub calls: MipsCalls,
    pub globals: MipsGlobals,
}

/// A CPU sampler view's fill (`winmac_game::mips::ViewFill`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewFill {
    /// The fill, replaced (with its entry), and the view's global.
    pub function: String,
    pub view: String,
    pub texture: ViewTexture,
    pub layout: ViewLayout,
}

/// Where a fill finds its texture: `{ global = "..." }` or
/// `{ getter = { call = "...", thrice = true } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ViewTexture {
    Global(String),
    Getter { call: String, thrice: bool },
}

/// `{ fixed = 8 }` or `{ by_height = { height = ..., at = ..., otherwise = ... } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ViewLayout {
    Fixed(usize),
    ByHeight { height: u16, at: usize, otherwise: usize },
}

/// What a table of the recording threads is addressed by
/// (`winmac_game::subrender::By`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Slot,
    Worker,
    Thread,
    Rank,
}

/// What an added thread's element starts as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fill {
    Zero,
    Ones,
    Copy,
}

/// What is done for the added elements after a building call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Call,
    Copy,
}

/// A static table with an element per recording thread
/// (`winmac_game::subrender::Table`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub rva: u32,
    pub len: usize,
    pub stride: usize,
    pub rows: Vec<usize>,
    pub by: By,
    pub fill: Fill,
    pub sites: u32,
    pub extra: Vec<u32>,
    /// `[displacement's offset, its value]`.
    pub fields: Vec<(u32, i32)>,
    pub fix: Vec<usize>,
}

/// A call that builds an array element by element, on its last element.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Built {
    pub call: Code,
    pub stride: usize,
    pub by: By,
    pub act: Act,
    pub rows: Vec<isize>,
    pub into: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotViewports {
    pub table: usize,
    pub create: u32,
    pub refresh: u32,
    pub allocate: u32,
    pub size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsyncQueue {
    pub alloc: Code,
    pub free: Code,
    pub size: usize,
    pub construct: Code,
    pub events_at: usize,
    pub event_create: u32,
}

/// An object's size site and the size that holds the added elements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grown {
    pub site: Code,
    pub size: u32,
}

/// A particle array inside its manager: offset, element size, fill byte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticleArray {
    pub offset: usize,
    pub element: usize,
    pub fill: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Particles {
    pub alloc: Code,
    pub free: Code,
    pub size: usize,
    pub constructor: u32,
    pub arrays: Vec<ParticleArray>,
    /// `[displacement's offset, which array]`.
    pub uses: Vec<(u32, usize)>,
}

/// `[subrender]`: more recording threads (`WINMAC_SUBRENDER_WORKERS`),
/// field for field `winmac_game::subrender::Subrender`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subrender {
    pub tables: Vec<Table>,
    pub wait_semaphores: usize,
    pub semaphore_create: u32,
    /// `[function, dirty bits]`.
    pub replay: Vec<(u32, u32)>,
    pub dirty_words: usize,
    pub run_phases: u32,
    pub count: Code,
    pub index_store: Code,
    pub tag_index: Code,
    pub rank_bounds: Vec<Code>,
    pub async_compute: Code,
    pub async_queue: AsyncQueue,
    pub context_slots: Code,
    pub track_slots: Vec<Code>,
    pub shadow_views: Vec<Code>,
    pub track_made: Code,
    pub built: Vec<Built>,
    pub slot_viewports: SlotViewports,
    pub grown: Vec<Grown>,
    /// The function that resets a table, and the table.
    pub reset_function: u32,
    pub reset_table: usize,
    pub particles: Particles,
    pub flag_at: usize,
    pub index_at: usize,
    pub added: Vec<u8>,
}

/// A store of the title's descriptor-table fillers
/// (`winmac_loader::descriptor_sites::Site`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescriptorSite {
    pub window: u32,
    pub store: usize,
    pub len: usize,
    pub bytes: Vec<u8>,
}

/// `[descriptor_sites]` (`WINMAC_HEAP_REPORTS`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescriptorSites {
    pub sites: Vec<DescriptorSite>,
}

/// `[map_budget]` (`WINMAC_MAPDATA_BUDGET`): the governor's limits and
/// where their immediates lie in the site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapBudget {
    pub site: Code,
    pub upper_at: Vec<usize>,
    pub lower_at: usize,
    pub above_lower_at: usize,
    pub upper: u32,
    pub lower: u32,
}

/// `[probe_guard]` (`WINMAC_GUARD_LOOKUP`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeGuard {
    pub site: Code,
    pub loop_head: Code,
    pub epilogue: Code,
}

/// A float of the title's read-only data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Float {
    pub rva: u32,
    pub value: f32,
}

/// `[time_step]` (`WINMAC_TIME_STEP_MAX`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeStep {
    /// The loads of the cap, and the offset of the displacement in each.
    pub sites: Vec<Code>,
    pub disp_at: usize,
    /// The cap itself, and the longer steps the loads can be aimed at.
    pub stock: Code,
    pub longer: Vec<Float>,
}

/// `[stream_budget]` (`WINMAC_STREAM_BUDGET`, `WINMAC_STREAM_POOL`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamBudget {
    /// The pager's init (a function with its entry), the pool's budget
    /// and the category budgets (globals).
    pub init: String,
    pub pool: String,
    pub category_budgets: String,
    pub categories: usize,
    pub sites: Vec<Code>,
}

/// `[shaders]`: the programs switches apply to, as the switch takes them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shaders {
    pub uav_size_level0: Option<String>,
    pub halves_whole_wave_lds: Option<String>,
    pub no_depth_write: Option<String>,
    pub texture_back: Option<String>,
    pub exposure: Option<Exposure>,
}

/// The program whose step `WINMAC_EXPOSURE_REALTIME` replaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exposure {
    pub program: String,
    pub step_byte: u32,
}

/// `[resolution]` (`WINMAC_OUTPUT`): where the title hands its saved output
/// size to its screen size, and what must change with a smaller one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolution {
    /// The block that applies the saved size (`winmac_loader::resolution`
    /// says the instructions it must hold).
    pub output: Code,
    /// The back buffers' pool check: `cmp rax, imm32 ; jbe +1 ; int3`.
    pub pool_check: Code,
    /// A divide by a count a smaller output can make zero:
    /// `div dword [rdi + disp32]`.
    pub divide: Code,
    /// Unused `int3` padding in the title's code, 15 bytes or more, for the
    /// divide's guard.
    pub padding: Code,
    /// The sizes the title has a display mode for, `[width, height]`.
    pub modes: Vec<[u32; 2]>,
}

// The sections from here on have no built-in table: what they hold is not part of WinMac. Without one its switch
// changes nothing and says so.

/// `[range_fix]` (`WINMAC_RANGE_FIX`, `apps/winmac` `title_fixes.rs`): the title's range allocator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeFix {
    /// The function that gives a slot its range (detoured, with its entry).
    pub slot_ensure: String,
    /// The allocator's own recursive lock (a global) and the functions that take and give it back.
    pub lock_object: String,
    pub lock: String,
    pub unlock: String,
    /// The patch of the free node's test, by name in `[patches]`: one site.
    pub free_node: String,
}

/// `[rain_fix]` (`WINMAC_RAIN_RANGE_FIX`, `apps/winmac` `title_fixes.rs`): the height range of the rain's view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RainFix {
    /// The function that prepares the view (detoured, with its entry).
    pub prepare: String,
    /// The two calls of the view's getter whose results the range is read from.
    pub reads: Vec<Code>,
    /// Where the two floats of the range lie in the view.
    pub range_at: usize,
}

/// `[series_x_temporal]` (`WINMAC_SERIES_X_TEMPORAL`, `apps/winmac` `hooks.rs`): the title's choice of upscaler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeriesXTemporal {
    /// The function that chooses (detoured, with its entry) and the global whose byte says what there is.
    pub choose: String,
    pub features: String,
    /// The bit of that byte that must be set, the choice that is changed, and what it becomes.
    pub feature: u8,
    pub from: u32,
    pub to: u32,
}

/// `[first_person]` (`WINMAC_FIRST_PERSON`, `apps/winmac` `hooks.rs`): the title's choice of camera.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstPerson {
    /// The function that chooses (detoured, with its entry) and the one that gives the state of the view and takes nothing.
    pub choose: String,
    pub view: String,
    /// Where in that state the view's number is, and the number of the title's own first person.
    pub number_at: usize,
    pub number: u32,
}

/// `[prompts]` (`WINMAC_PROMPTS`, `apps/winmac` `prompts.rs`): how the title's user interface finds the movie with its button symbols.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prompts {
    /// The global that points to the function which gives the address of a movie, and the function that gives a string of the interface a text.
    pub address: String,
    pub assign: String,
    /// The number of a symbol and the button it shows (`crate::prompts::Control::from_word`).
    pub icons: std::collections::BTreeMap<String, String>,
}

/// `[prompts_live]`: what symbols need that change while they are on the screen. Without it a symbol stays what it was when the
/// title loaded it. It is a section of its own because a version from before 29 December 2026 refuses a `[prompts]` with more in
/// it than it knows, and passes over a section it does not know: whoever goes back to one keeps the symbols.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptsLive {
    /// The function that finds a class of the interface by its name (detoured): its first whole instructions, which hold no
    /// place that depends on where they lie. Its place is here and not in `[functions]`: if it is not right, only this is given
    /// up.
    pub search: Code,
    /// The number of a symbol that is `other` in `[prompts]`, and the way of the direction pad it shows.
    pub ways: std::collections::BTreeMap<String, String>,
}

/// `[seat]` (`WINMAC_SEAT`, `crates/winmac-hle` `seat.rs`): how to see in the title whether the player sits at the wheel.
/// Its places are here and not in `[globals]`: they are checked when it is placed, so that one which is not right costs
/// this section alone and not the whole profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seat {
    /// The function that runs in every frame while the title's map is open (detoured): its first whole instructions, which
    /// do nothing but put registers aside.
    pub map: Code,
    /// Bytes of the title's data that are all 0 while it is being played, and the pointer to the player's figure.
    pub stopped: Vec<u32>,
    pub player: u32,
    /// In anything of the title's world: the byte that says what kind of thing it is, and the 32 bits that name it.
    pub kind_at: usize,
    pub handle_at: usize,
    /// In such a name: the bits of its number, and those of the table it is in.
    pub number: u32,
    pub table: u32,
    pub people: Things,
    pub vehicles: Things,
    /// The parts of a person that say which vehicle it is in, the usual one first.
    pub riding: Vec<Riding>,
    /// The byte that says which part of a vehicle its seats are.
    pub seats: u32,
    /// In that part: the byte with the number of the seat at the wheel, who sits on each seat, and how many seats that can be.
    pub driver_at: usize,
    pub sitting_at: usize,
    pub sitting: usize,
    /// Pointers to where all people are, the second for a moment in which the first is null, and there how large one is.
    pub everybody: Vec<u32>,
    pub size_at: usize,
    /// In a vehicle: the pointer to its model. In a model: the byte whose bits say that it is one of a vehicle.
    pub model_at: usize,
    pub model_kind_at: usize,
    pub model_kind_bits: u8,
    pub model_kind: u8,
    /// In such a model: the class of the vehicle, and the classes that fly.
    pub class_at: usize,
    pub aircraft: Vec<u32>,
}

/// `[pad_effects]` (`WINMAC_DUALSENSE_TRIGGERS`, `apps/winmac` `pad_effects.rs`): where the title hands its pad the effects
/// it has for the pad's parts, those for the triggers too. Checked when it is placed, as `[seat]` is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PadEffects {
    /// The pointer to the function that takes them, in the title's fixed data, and that function (detoured).
    pub slot: u32,
    pub function: u32,
    /// The numbers of the left and the right trigger among the parts of a pad.
    pub left: u32,
    pub right: u32,
    pub kinds: EffectKinds,
}

/// The numbers of the kinds of effects (`winmac_hle::modules::gameinput::triggers::Sort` says what each is).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectKinds {
    pub off: u32,
    pub push: u32,
    pub point: u32,
    pub buzz: u32,
    pub push_zones: u32,
    pub slope: u32,
    pub buzz_zones: u32,
}

/// One kind of thing in the title's world, and where the pointers and numbers of its tables are (`winmac_hle::seat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Things {
    pub kind: u8,
    /// Its table, as a name has it.
    pub table: u32,
    /// How many parts each can have, in which place each part of it is, and those places.
    pub width: u32,
    pub slots: u32,
    pub parts: u32,
}

/// A part of a person that says which vehicle it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Riding {
    pub part: usize,
    /// The byte and its bit that say whether it is in one, and the pointer to it.
    pub bit_at: usize,
    pub bit: u8,
    pub vehicle_at: usize,
}

/// `[console_sync]` (`WINMAC_RAGE_SYNC_CLEAR_OPT`, `WINMAC_METAL_ENHANCED_BARRIER_OPT`): the flags of the console's
/// pipeline syncs that only renew caches Apple GPUs keep whole by themselves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsoleSync {
    /// Of either sync.
    pub cache_only: u32,
    /// Of the sync at the top of the pipe, which waits for no work.
    pub top_cache_only: u32,
}

/// `[compute]`: the compute programs some switches apply to (`winmac_gpu::title_programs`). A name stands for every
/// program whose name begins with it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Compute {
    /// `WINMAC_M4_EARLY_COMPUTE_OPT`; `early_within`: programs of any name that begins with the first and holds one of
    /// the others.
    pub early: Vec<String>,
    pub early_within: Vec<String>,
    /// `WINMAC_M4_MID_COMPUTE_OPT`, first and second tier.
    pub tier1: Vec<String>,
    pub tier2: Vec<String>,
    /// `WINMAC_M4_IND_COMPUTE_OPT`: indirect producers and their receivers.
    pub tier3: Vec<String>,
    pub tier4: Vec<String>,
    /// `WINMAC_M5_LOCKSTEP_BAR_FUSE=2`, and those `=3` adds.
    pub bar_fuse: Vec<String>,
    pub bar_fuse_more: Vec<String>,
    /// `WINMAC_M5_FC_CHAIN`: whole hashes.
    pub fc_chain: Vec<String>,
    /// The default of `WINMAC_METAL_BARRIER_AFTER_PIPES`: whole hashes.
    pub barrier_after: Vec<String>,
}
