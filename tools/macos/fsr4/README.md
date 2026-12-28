# Native FSR 4 for WinMac

This optional adapter encodes the **FSR 4.1.2 INT8 Lite** temporal upscaler. On
Apple GPU family 10 (M5) it uses Metal Performance Primitives, on the families
7 to 9 (M1 to M4) the port's SIMD path. That one computes the same numbers and
takes longer. `WINMAC_FSR4_BACKEND=simd` takes it on an M5 too, to test it. It
also has to be set for `build.sh`, which then checks the shader of that path:
`fsr411_simd.metal`, which an M5 does not need. The adapter uses the community
[Metal port at v3.2](https://github.com/UzenUPoZiTiV4ik/fsr4-native-macos/tree/e9d12070dd9b81dc7ec1725368c71a4d3859a108),
its release crossover-v4.7, which WinMac installs from v0.1.8 on,
or [the native port at crossover-v4.8](https://github.com/mfxswitch/omniscale/tree/crossover-v4.8)
(the repository was called pikandchute/fsr4-native-macos before).
The adapter verifies each supported source tree separately. Each version
requires the matching graph revision: v3 for the first, v5 for the others.
`build.sh --check ROOT` only answers, with its exit code, whether the source
in ROOT is one of them.
AMD describes the upstream algorithm in
[FSR Upscaling](https://gpuopen.com/amd-fsr-upscaling/).
This is an experimental Apple Silicon integration. Optional lossy models and
image sharpening are outside the adapter; frame generation stays MetalFX's.

## Local build

Use macOS 26 or newer, an Apple chip, Xcode with the macOS SDK, Python 3
and Rosetta for the x86_64 bridge. Supply a trusted, prepared native runtime
with its model and matching compiled graphs in their original location.
A bare source checkout lacks the graph cache. The build hashes its source
inputs before compiling the header-only runtime. It adds fence synchronization
in a temporary copy and disables the runtime's graph-builder subprocesses.
The external installation remains untouched.

Setup gets such a runtime with `./Start.command amd`: the model from AMD's
FidelityFX SDK, the port and its prepared steps from the author's release
crossover-v4.8, each file with its checksum
([how](../../einrichten/README.md)). Nothing of it is in this repository. The
steps come as Metal text and macOS compiles them on the first use.

From the WinMac repository root, run the windowless functional test with

```sh
export WINMAC_FSR4_ROOT="$HOME/Library/Application Support/fsr4-native-macos"
WINMAC_FSR4=1 sh tools/macos/fsr4/smoke.sh
```

`WINMAC_BRIDGE_ARCH=arm64` tests the adapter of the ARM64 bridge instead,
which needs no Rosetta. Setup runs this test before it uses a runtime.
Where FSR 4 does not work, the line `FSR 4 does not work here: ...` says at
which of the six pictures and why, also when Metal itself ends the test
(code 134). `tools/macos/tests/fsr4-probe.sh` checks these lines without
AMD's files.

For the full bridge, set `WINMAC_BUILD_FSR4=1` when invoking
`tools/macos/metal-bridge.sh` with its usual output directory and Windows
compiler. Keep the same absolute `WINMAC_FSR4_ROOT` at build time and runtime.
The bridge process needs read access to that directory's `src` and `build`
subdirectories. Set `WINMAC_FSR4=1` or `WINMAC_FSR4=412` to opt in at runtime.
The default is off. No model or runtime installer runs from these scripts.

Build the optional bridge into its own folder. The native launcher uses it
when `WINMAC_FSR4=412` or `1` is requested. An explicit `BRIDGE_DIR` still
wins. The regular bridge remains available.

```sh
WINMAC_BUILD_FSR4=1 sh tools/macos/metal-bridge.sh target/metal-fsr4 \
    "$(brew --prefix)/bin/x86_64-w64-mingw32-gcc"
```

## Our own ways on the M1 to M4

These chips compute FSR 4 on the port's SIMD path, which takes about twice as
long as the path of the M5. `net.py` and `ways.py` put other forms of its steps
into the temporary copy. All of them compute the same numbers. Each has a name.
The last column is the GPU time of the whole upscaler on an M5 Pro with
`WINMAC_FSR4_BACKEND=simd`, 1280 x 720 to 1920 x 1080. Nobody has measured an
M1, M2, M3 or M4 yet.

| Name | What it does | M5 Pro |
| :-- | :-- | --: |
| `out_tile` | the last step reads the prepared color once a group, not nine times a pixel. The port has this and uses it on the M5 only | -5 % |
| `in_tile` | the same for the first network step | 0 % |
| `in_once` | one walk over the picture for the check of the color and the brightness of the tiles, where the port has three; no copy of color and depth | -2 % |
| `in_direct` | both tiled steps prepare the color while they load it, so there is no picture with the prepared color (14 MB at 720p) | -6 % |
| `netfp` | our own kernels for the network: they round in FP32 and have the power of two of each step in the weights. Compiled for M1 to M4 they are about a third shorter than those of the port | -2 % |
| `net7` | `netfp`, and seven matrix products instead of eight wherever pairs of 8x8 blocks meet (Strassen's way) | -4 % |
| `netds` | `netfp`, and step 4 is computed inside step 1. The tensor between them is not read again and one dispatch goes away | -2 % |
| `netdirect` | `netfp` without threadgroup memory | -1 % |

`WINMAC_FSR4_WAYS=in_once,in_direct,net7` takes these three. Together a picture
takes 1.97 ms instead of 2.25 ms on that M5 Pro, 12 % less. From 2560 x 1440 to
3840 x 2160 it is 7.6 ms instead of 8.8 ms. Empty or unset is the port's own way, and so
it is always on an M5, unless `WINMAC_FSR4_BACKEND=simd` is set. If a runtime has
other source lines than these files know, the names are missing and nothing else
changes. That is so with v3.2.

Which names are faster differs from chip to chip: they use more registers or
more memory of a group. So the Mac measures it. `tune.sh RESULT.json` builds the
same adapter and computes a made-up scene from 1280 x 720 to 1920 x 1080, each
name in turns with the port's own way. That takes a few seconds, 6 to 7 on the
M5 Pro. A name is chosen if it is more than 1 % faster and more than twice the
spread, on top of the names already chosen, and if 36 pictures are the same byte
for byte. If something else disturbs the graphics chip, an unclear answer is
measured again. Setup runs it after each build on chips before the M5. The
starter then sets `WINMAC_FSR4_WAYS`, and each session log has a line `FSR 4 on
this chip`.

At the end the choice is compared with the port once more from 2560 x 1440 to
3840 x 2160. The port has other programs there, and its author saw the last step
with tiles get slower in 4K on an M2 Max. If the choice is not faster there, or
one of twelve pictures differs, the game gets it at 1080p only. Where the
runtime has no 4K, or a picture would take more than 40 ms, this part is left
out.

The comparison of the pictures is no formality. `in_tile` and `in_direct` do the
arithmetic of the port in another program with fast math, and the compiler of a
chip may round it in another way there. On the M5 Pro all names give the same
bytes. With Metal's shader validation, which compiles differently, these two do
not. A name that gives another picture is left out and marked in the result with
`same_pictures: false`, and the next best one is taken, for example `out_tile`.

The `net` names work with whole numbers, so they give the same bytes with every
compiler. The adapter proves from the weights at hand that no sum leaves the 24
bits FP32 holds exactly. If that fails, or a kernel does not compile, the port's
own steps stay.

## The port straight from its author

Setup can also load the port itself (tools/einrichten). Its release crossover-v4.8
has two faster steps only for titles that hand over an exposure. This title leaves
the exposure to FSR 4. `wide.py` makes both steps for it from the texts the release
does hold: the wide last step of the M5, and the first step that `in_direct` needs on
the chips before. On an M5 Pro a picture from 1280 x 720 to 1920 x 1080 takes 1.06 ms
with them instead of 1.17 ms, and it is the same byte for byte. Every text it reads
and every one it writes has a fixed checksum. If one is another, the release computes
as it came. Nothing that was loaded is run for this: `wide.py` only reads it.

## Separate v4.8 installation

The launcher can pick a prepared v4.8 bridge for the Series X temporal
profile at 1920 × 1080. The regular FSR 4 Lite choice stays in the launcher.
The existing v3.2 adapter and external runtime remain available. Set
`WINMAC_FSR4_V48=0` in the advanced environment settings to use
the previous installation on the next launch. Explicit bridge, DLL and
runtime overrides take precedence.

A local v4.8 bundle lives in
`~/Library/Application Support/WinMac/FSR4-Lite-v4.8`.
It includes a source manifest, the original INT8 Lite model and
prepared v5 graphs. On the measured M5 path, Lite uses all pixels and
the original nine Gaussian weights. The optional 720p wide post-processing
kernel requires inverted depth, auto-exposure, low-resolution motion vectors
and a successful GPU layout check. The regular graph and MetalFX fallback
remain available. The runtime cannot start a graph compiler or installer.

To rebuild the bridge for an existing local bundle, run

~~~sh
export WINMAC_FSR4_ROOT="$HOME/Library/Application Support/WinMac/FSR4-Lite-v4.8"
WINMAC_FSR4=412 sh tools/macos/fsr4/smoke.sh
WINMAC_BUILD_FSR4=1 sh tools/macos/metal-bridge.sh target/metal-fsr4-v48 \
    "$(brew --prefix)/bin/x86_64-w64-mingw32-gcc"
unset WINMAC_FSR4_ROOT
~~~

## Series X at 1080p

Select **Play → Console profile → Series X** and **Output size → 1920 × 1080**.
On **Graphics → Upscaler**, select **FSR 4 Lite** or **MetalFX Temporal**.
The launcher remembers the selection for the next start. Both choices request
1280 × 720 input and 1920 × 1080 output on the supported build. Frame
generation, if you turn it on, takes the same depth and motion with either
choice. With other profiles or sizes the FSR selection uses the
standard temporal path. The optional bridge and the local model are required
for FSR. The scaling filter further down the page controls the final display
pass independently.

An output above 1920 × 1080 needs a runtime that has the parts for up to
3840 × 2160 (`fsr412_2160_…` and `fsr412_native_2160` in its `build` folder).
The window of `Start.command` looks for them and leaves FSR 4 grey without
them; MetalFX goes at every size. An output of 3840 × 2160 ran in the title
for a few minutes so far.

The original Series X path uses its own TAA2 resolve. A final MetalFX
spatial filter at display resolution supplies no depth or motion vectors.
An optional comparison mode selects the title's FidelityFX interface
when its capability flag is present. See the [LARP mode selection notes](https://github.com/larpcity/larp/commit/e6f4f6c478)
and [title profile](https://github.com/larpcity/larp/blob/3bb6c42728a1a07f23fb542ed3f57106caa5734a/crates/larp-game/src/hooks.rs#L1905-L1920).

Use the following variables together with the existing launcher settings.
The comparison requires the Series X console profile, a recognized title
build, a 1920×1080 display target and the Metal temporal provider.

```sh
export WINMAC_GPU=metal WINMAC_OUTPUT=1920x1080 WINMAC_CONSOLE=series-x
export WINMAC_FIDELITYFX_METALFX=temporal WINMAC_SERIES_X_TEMPORAL=1
export WINMAC_METALFX_FG=0
```

In this mode the render size is 1280×720, matching TAA2. It takes
precedence over the separate Balanced preset. Leave `WINMAC_FSR4` off
for MetalFX Temporal, or select `412` with the optional bridge built.
Unset `WINMAC_SERIES_X_TEMPORAL` to restore the usual route on next start.
The picker checks the profile at startup. Verify dimensions and actual
frame dispatches in the log. Provider registration alone proves neither.

The smoke test requires both graphs
`build/fsr412_1080_di1_lm1_jm0_cs0_ae0_o1_up0_pc1_v3` and
`build/fsr412_1080_di1_lm1_jm0_cs0_ae1_o1_up0_pc1_v3`, the native weights and
parameters in `build/fsr412_native_1080`, and the initializer recorded in
`bindings.json`. Its absolute path must resolve. A game needs its own matching
variant for the output tier, depth convention, motion-vector flags and exposure.
Metal compiles helper and neural shaders on the first frame and verifies the
MPP layout. That first frame can stall. Incomplete caches, invalid inputs or an
unsupported GPU return zero so the caller can use its existing scaler. An
asynchronous GPU failure disables this adapter for subsequent frames.

## Temporal contract

`build.sh ROOT OUTPUT.o` generates `winmac_fsr4.h` beside the object.
Link with libc++, Foundation, Metal and MetalFX. Both entry points encode
onto a retained, uncommitted command buffer. The caller submits it and
preserves queue order. Provide a fence if the bridge uses untracked textures.

* `winmac_fsr4_encode` takes the already configured MetalFX scaler and WinMac
  flags. A reactive mask requests the original path to preserve its effect.
* `winmac_fsr4_encode_frame` takes a stable stream identity, source textures
  and explicit metadata. Supply linear scene color before temporal filtering
  and before the HUD, matching depth with the correct reversed-Z flag, and
  signed motion vectors. The tested inputs are RGBA16Float, R32Float and
  RG16Float. Use a separate shader-writable RGBA16Float output. All textures
  are single-sample 2D with active content at the origin.
* Scaled motion is previous position minus current position in pixels, with
  positive Y down. Supply the actual projection jitter in input pixels,
  independently of whether it is present in motion. Pass the correct
  pre-exposure and either a 1×1 exposure texture, automatic exposure, or
  neutral exposure if the scene uses unity. The tested graphs use
  render-resolution motion without jitter, reversed depth and either manual
  or automatic exposure. When the game requests automatic exposure the
  adapter ignores the fallback's neutral 1×1 texture.
* The adapter stages floating-point HDR color in the runtime's region copy.
  An integer exponent check replaces non-finite channels with zero before
  exposure reduction and history updates. The original texture is read-only.
  RGBA16Float input uses RGBA16Float scratch. Other floating-point inputs
  use RGBA32Float. The same fence and barriers cover the region copy.
* Set reset for a camera cut. Call `winmac_fsr4_invalidate()` when a frame is
  skipped. Reset the original scaler's history when returning to it. One
  temporal stream is cached at a time.

An existing spatial upscale draw and its dimensions alone cannot establish
the temporal inputs. Verify depth, velocity, jitter and exposure at the scene
resolve before adding any draw-specific dispatch. The wrapper only processes
frames explicitly submitted by the bridge. Check for an encoded variant
ending in `int8-mpp` and a successful command completion when testing a title.

## Test coverage

On an Apple M5 Pro, the synthetic test produced six finite 1920×1080 outputs
from a 1280×720 input with dark and bright reference patches. Two direct
frames exercise a reset followed by history with alternating jitter. A third
uses the bridge's MetalFX entry with a separate stream. A fourth exercises
the automatic exposure graph (`ae1`) requested by the game, even when the
fallback uses a unit exposure texture. The fifth injects a pixel with
infinities and a NaN and verifies that the input is unchanged. The sixth
checks the following frame with history. The probe checks both patches and
initializes the destination to NaNs before each dispatch.
Deliberately invalid requests log fallback messages. A successful run ends in
`PASS`. The functional test establishes neither in-game routing nor a speedup.

v3.2 and v4.8 passed on that Mac, each with the adapter for both processors.
v4.7 was not at hand: its checksums and its layout follow from WinMac's own
`build.sh`, and nobody here has run it.

## Provenance

The port's [runtime header](https://github.com/UzenUPoZiTiV4ik/fsr4-native-macos/blob/e9d12070dd9b81dc7ec1725368c71a4d3859a108/src/fsr411_runtime.h)
and [Lite session loader](https://github.com/UzenUPoZiTiV4ik/fsr4-native-macos/blob/e9d12070dd9b81dc7ec1725368c71a4d3859a108/src/fsr412_session.inc)
carry MIT notices. Preserve applicable notices when distributing builds.
The `fsr411` namespace is shared by the port's 4.1.1 and 4.1.2 code. This
adapter explicitly selects the 4.1.2 Lite model and native backend.

The [upstream model importer](https://github.com/UzenUPoZiTiV4ik/fsr4-native-macos/blob/e9d12070dd9b81dc7ec1725368c71a4d3859a108/tools/fsr412_import_model.py)
identifies a separate AMD driver data source: the port's steps `pre` and `post`
come from there. The same model is also in AMD's FidelityFX SDK 2.4.0, in
`amd_fidelityfx_upscaler_vk.dll`, which AMD's licence file names under MIT.
Setup takes the model from that file. The runtime verifies the
27,392-byte common Lite initializer against SHA-256
`4b9898da719dc2dca5dc45fd71dec5f80bdb9886a580fe3038af59efe637d55e`.
Check applicable rights separately for the driver data and generated graphs.
Keep the provider, weights, compiled shaders, generated objects and any game
content outside source control.
