// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// Where Metal gets the bytes of a converted shader from (convert_as in tools/macos/metal-bridge.sh). Each is a file of its own in the shader cache. It used to be read into
// memory whole and copied once more for Metal, and that copy stays for as long as Metal holds the library or a function of it: memory of the game's own, which macOS can only
// compress or write to the disk. Now the file is mapped and Metal is given the place in it. Such pages are the file's: macOS drops them when it needs room and reads them again.
// WINMAC_METAL_IR_MAPPED=0: copies, as before.
//
// A mapped file must not get shorter while somebody reads it, or the program ends. None does: a file of the cache is written under another name and then renamed over the old one
// (convert_as, and the workshop's verbessern.py), and what is mapped then stays as it was until nobody has it any more, also when the file is deleted. Nobody writes into one, and
// a session has a cache of its own (kopie.py). The bytes begin at any address, as they do in the file: Metal's data objects promise no other. Should Metal refuse such a
// library and take a copy of it, the rest of the session goes with copies (shader_library).
//
// tools/macos/tests/shader-file.sh checks it without a GPU.
static _Atomic int shader_mapped = -1;              // WINMAC_METAL_IR_MAPPED, or 0 once Metal refused one
static _Atomic u64 shader_files, shader_told_at;    // taken from their files so far, and when the log last said so
static _Atomic long long shader_held, shader_held_bytes;        // of all that got no copy: how many Metal still has

static int shader_mapped_on(void)
{
    int on = atomic_load(&shader_mapped);
    if (on < 0) {
        const char *e = getenv("WINMAC_METAL_IR_MAPPED");
        int asked = !(e && !strcmp(e, "0"));
        on = atomic_compare_exchange_strong(&shader_mapped, &on, asked) ? asked : on;
    }
    return on;
}

// A file of the cache, nil if there is none
static NSData *shader_file(NSString *path)
{
    return shader_mapped_on() ? [[NSData alloc] initWithContentsOfFile:path options:NSDataReadingMappedAlways error:NULL] : [NSData dataWithContentsOfFile:path];
}

// `len` bytes of `whole` from `at` on, for Metal. Without a copy `whole` stays until Metal lets go of them, and nobody may change it from here on.
static dispatch_data_t shader_bytes(NSData *whole, size_t at, size_t len, int copy)
{
    const char *from = (const char *)whole.bytes + at;
    if (copy) return dispatch_data_create(from, len, NULL, DISPATCH_DATA_DESTRUCTOR_DEFAULT);
    atomic_fetch_add(&shader_held, 1);
    atomic_fetch_add(&shader_held_bytes, (long long)len);
    __block NSData *held = whole;
    return dispatch_data_create(from, len, dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
        held = nil;
        atomic_fetch_sub(&shader_held, 1);
        atomic_fetch_sub(&shader_held_bytes, (long long)len);
    });
}

// The library in them, made by `make` (newLibraryWithData). `file`: `whole` is a file of the cache.
static id shader_library(NSData *whole, size_t at, size_t len, int file, id (^make)(dispatch_data_t data))
{
    const int mapped = shader_mapped_on();
    id library = make(shader_bytes(whole, at, len, !mapped));
    if (!library && mapped && (library = make(shader_bytes(whole, at, len, 1)))) {
        if (atomic_exchange(&shader_mapped, 0)) fprintf(stderr, "winmac_metal: Metal takes a converted shader only as a copy, so all are copied from here on\n");
    }
    if (!library || !mapped || !file) return library;
    const u64 files = atomic_fetch_add(&shader_files, 1) + 1, now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    u64 told = atomic_load(&shader_told_at);
    if ((!told || now - told >= 60000000000ull) && atomic_compare_exchange_strong(&shader_told_at, &told, now))
        fprintf(stderr, "winmac_metal: converted shaders are used in their files, without a copy in memory (WINMAC_METAL_IR_MAPPED=0: copied): %llu so far, and Metal still has %lld with %.0f MB\n",
                files, atomic_load(&shader_held), atomic_load(&shader_held_bytes) / 1e6);
    return library;
}
