#!/bin/sh
# Buffer views that go before their buffer (WINMAC_METAL_VIEW_AGE): what the bridge and winmac.exe have to keep to for that. The rules themselves are tested in
# crates/winmac-gpu/src/view_age_tests.rs. Here is only what would be lost without a word. No GPU is asked for anything.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
bridge="$root/tools/macos/metal-bridge.sh"
gpu="$root/crates/winmac-gpu/src"
part() { sed -n "/$1/,/^}/p" "$2"; }
has() { grep -qF -- "$1" || { echo "missing: $1"; exit 1; }; }

# The bridge takes what it releases off the list of what the GPU keeps in memory. A view of a buffer is not on it, but the buffer is, and stays.
part '^static NTSTATUS release_handle(' "$bridge" | has 'const int of_buffer = [object conformsToProtocol:@protocol(MTLTexture)] && ((id<MTLTexture>)object).buffer != nil;'
part '^static NTSTATUS release_handle(' "$bridge" | has 'if (!from_heap && !of_buffer && [object conformsToProtocol:@protocol(MTLAllocation)]) {'
# It says so with each view, and without that winmac.exe lets none go: an older bridge would take the buffer off.
part '^static NTSTATUS make_buffer_view(' "$bridge" | has 'a->ok = 1 | 2;'
part '^    pub(crate) fn buffer_view(' "$gpu/metal/mod.rs" | has 'if a.ok & 2 != 0 {'
has 'let fine = RELEASES_ALONE.load(Ordering::Relaxed);' < "$gpu/descriptor/aging.rs"

# Every way a kept entry is found asks whether its view stands: the two that go by the wrap, and the one that goes by the epoch.
[ "$(grep -c 'TYPED.again(' "$gpu/descriptor/metal.rs")" = 3 ] || { echo "a way to a kept entry does not ask for its view"; exit 1; }
# One place makes the views and hands their numbers out, with the mark that is kept beside them.
[ "$(grep -c '\.ask_or_make(\|\.ask(' "$gpu/descriptor/metal.rs")" = 1 ] || { echo "a second place asks for views"; exit 1; }
has '    meta.mark = mark;' < "$gpu/descriptor/metal.rs"
[ "$(grep -c 'mark: meta.mark' "$gpu/descriptor/metal.rs")" = 1 ] || { echo "an entry is kept without its mark"; exit 1; }
# The look waits for whoever is writing a slot, and asks the heaps and the entries still to be written.
has '        || crate::metal::memory::BUILDING.settle(PATIENCE),' < "$gpu/descriptor/aging.rs"
has '    let heaps = |ids: &[u64]| super::named_views_by(&[ids, &before].concat(), |read| above.aside(read));' < "$gpu/descriptor/aging.rs"
has '        |ids| named.insert(heaps(ids)).clone(),' < "$gpu/descriptor/aging.rs"
part '^fn named_views_by(' "$gpu/descriptor/metal.rs" | has 'LATE.lock()'
# From that list an entry is on its way through the GPU before a slot names its view: it is asked for there, too, and put there under the list's lock.
part '^fn named_views_by(' "$gpu/descriptor/metal.rs" | has 'ON_THE_WAY.lock()'
part '^fn take_waiting(' "$gpu/descriptor/metal.rs" | has '    let on_the_way = OnTheWay::of(&taken);'
part '^pub(crate) fn take_late(' "$gpu/descriptor/metal.rs" | has 'Published(kept, on_the_way)'
# Nobody waits for it: it asks whether a lane is free and never waits in one, and it is not put aside with a lock in its hands.
part '^    fn settle_lanes(' "$gpu/metal/gate.rs" | has 'try_write()'
has '    let above = pace.map(|_| Above::enter());' < "$gpu/descriptor/aging.rs"
# What went is looked for once more before it is released.
has '    let (fine, stay) = views.release(&named.unwrap_or_else(|| heaps(&[])));' < "$gpu/descriptor/aging.rs"
has '                release(&fine);' < "$gpu/descriptor/aging.rs"
# What goes waits until the GPU is through with what was submitted.
has 'crate::metal::memory::bury_view(view)' < "$gpu/descriptor/aging.rs"
echo "view-age: fine"
