# Setup

`einrichten.py` checks this Mac, builds HybridMac and remembers where everything is.
In the app it is the page with the steps on a new Mac, and later the button **Run Setup** on the tab **This Mac**. In a terminal:

```sh
/usr/bin/python3 tools/einrichten/einrichten.py check     # what is there and what is missing; changes nothing
/usr/bin/python3 tools/einrichten/einrichten.py run       # the whole setup
/usr/bin/python3 tools/einrichten/einrichten.py downloads # what it would download on an empty Mac; looks at nothing here
```

Run it again at any time: finished steps are skipped, and Ctrl+C loses nothing that is finished.

HybridMac needs macOS 27. On an older one Setup says so in one sentence, before it asks, loads, builds or changes anything: "HybridMac needs macOS 27.
This Mac has macOS 26.4." An older version of HybridMac that is already there stays in use. `check` says it too.

## What it asks you

One question: Setup shows a list of everything it would download (what, from where, how big, together) and asks once. If nobody answers, the answer
is no, nothing is downloaded, and one sentence says what is missing. After the yes it works alone. The app shows this list on its first page, before
anything is loaded, and Setup asks again only for something that was not on it. Only what is missing here is in the list:

| Download | Source | Size |
|---|---|---|
| Build tools: rustup, llvm, lld, mingw-w64, bison, flex, pkgconf and freetype | Homebrew | about 3.3 GB on disk |
| The Rust version named in `rust-toolchain.toml` with its Windows target | static.rust-lang.org | about 0.7 GB on disk |
| The Rust packages named with checksums in `Cargo.lock` | crates.io | about 22 MB |
| The few files of the original WinMac that the build needs but this repository does not contain (reasons in `NOTICE`, names and checksums in `original.json`) | its author's GitHub page | about 0.2 MB |
| The source of the 72 ray tracing programs of the original WinMac | its author's GitHub page, checked with the Git checksum in `ersatz.py`; `strahlen.py` puts a guard around every ray and a fixed limit into every loop before they are compiled | about 6 MB |
| One file of the original WinMac v0.1.15 with its fixes for the water and fog of the game | its author's GitHub page, checked with the checksum in `korrekturen.py` | 16 KB |
| Eight files of the original WinMac v0.1.15 with the places in the game that Series X needs for FSR 4 and MetalFX, with the program after which the game forgets a barrier, with the place where it chooses its camera, for first person, with the way to its button symbols, and with where it says who sits at the wheel | its author's GitHub page, checked with the checksums in `notizen.py` | 290 KB |
| The source code of Wine 11.23 | dl.winehq.org, checksum in `wine_bau.py` | 47 MB |
| A small signed start program for that Wine | the release of MetalSharp Wine 16.0 on GitHub, checksums and signature in `lader.py` | about 7 MB |

FSR 4 and AMD Redstone are not in this list. They have a command and a button of their own, see below.

Three things only you can do:

1. **Xcode command line tools** and **Rosetta**: macOS opens its own window or shows a licence. The app and [install.sh](../../install.sh) start both
   for you.
2. **Homebrew**: its installer asks for your password.
3. **Apple's Game Porting Toolkit** (tested with 4.0 beta 4): Apple gives it only to people who sign in. Setup finds the `.dmg` in Downloads or on
   the Desktop by itself and opens it read-only. If it is missing, [Apple's page](https://developer.apple.com/games/game-porting-toolkit/) opens in the
   browser, the build tools are installed meanwhile, and Setup goes on as soon as the file is complete. Dragging the file into the window or
   `--gptk PATH` works too. The app looks only in Downloads and opens the page when you click on its button. A toolkit without all the parts HybridMac
   needs, as in older versions, is not taken: Setup says so at once and asks for the newest one, also when it took such a toolkit over earlier.

Your copy of the game is chosen in the starter. Setup never searches your Mac for it.

Wine takes about 3 minutes on a MacBook Pro with M5 Pro. No other Mac was measured. Setup wants 20 GB of free space, and 10 GB for another version
after the first.

Before a version counts, Setup starts its program once without the game and without a window: it has to answer, and to load its graphics bridge. If
something cannot be built or fails there, Setup names the reason and switches nothing: the version you had stays in use.

## Where the Wine comes from

Setup builds it from Wine's own source code, with the changes in `tools/macos/patches-arm64`. You do not need another program for it. A finished
Wine from somewhere else does not work here: it lacks these changes and Apple's translator for the code of the game.

One small part nobody can build at home. macOS lets a native program use that translator only if Apple has signed a permission for it into the
program. MetalSharp Wine publishes such a start program, signed and notarized by Apple. It is Wine's own loader. Setup takes these six files out of
the release, checks each checksum and the signature, and uses them unchanged.

Controllers do not need it: the game gets them from macOS directly, and only a DualSense was tested so far. For the choice **Controller (backup)**
this Wine knows controllers too, through Apple's GameController; that was tried with an artificial one only, not with a real device yet.

Setup takes nothing out of CrossOver by itself, also when it is on your Mac. Until 25 December 2026 it did, and a Wine made that way stays in use as long
as it fits, with or without CrossOver. `--wine own` replaces it. Whoever wants the Wine of a CrossOver Preview (tested with 20261211) says
`--wine crossover`. The choice is remembered, for updates too.

## What it makes

Everything lives outside this repository, so nothing of Apple, CodeWeavers or a game can be committed by accident:

```
~/Library/Application Support/WinMac-Hybrid/
    pfade.json                 where everything is (read by the starter and the shader workshop)
    nur-lokal/                 your private folder, see below; the loaded files of the original, the ray tracing programs built
                               from them, the fixes for water and fog, the title notes for Series X, FSR 4 and Redstone are kept here too
    geladen/                   what `amd` is loading; gone when it is finished
    werkzeug/spirv-cross       the converter for Redstone, so that an update needs no network
    fassungen/<commit>/        one folder per built version: winmac.exe, bruecke-arm/ (the graphics bridge), fassung.json
    wine-arm/<id>/             ARM64 Wine, built here from Wine's source, with Apple's translator
    prefix/                    an empty Wine profile for each Wine; every start plays on a fresh copy
    apple/gptk/lib/            the libraries of your own toolkit
    speicher/<graphics chip>/  the shader workshop (tools/shader-werkstatt)
    protokolle/                the output of the last builds
~/Library/Caches/winmac-hybrid/   work files of the builds; can be deleted at any time
```

`einrichten.json` keeps how long each step took on this Mac, so the next run can say it.

## Versions and going back

Each version has its own folder, named after its commit. `build` makes a new one and leaves the one in use alone, `switch` only changes
`pfade.json`, and the old version and its Wine stay until you `remove` it. An update uses `build` too. If it built the ray tracing programs again,
they wait in `nur-lokal/ersatz.neu` until `switch` puts them in the place of the old ones, so an update that stops halfway changes nothing. When it is
done, it removes the versions that are older than the last five. Those with changes of your own or with Classic in them stay.

`switch` changes only the program. To get everything back as it was in one of the last five versions, with the source and the window, use **Go back to
previous version…** in the window or `tools/update/update.py versions` and `back`. If that version is not built any more, its own Setup builds it first. The
version you leave is then called `<commit>.left`, so that nobody mixes it with the older source by accident. The next update to it takes it as it is and does
not build it again. `remove <commit>.left` deletes it.

Earlier versions had a second way to run the game: Classic, with everything under Rosetta. New ones do not have it any more. An earlier version keeps it:
`versions` names it, `switch` goes back to it, and its Wine in `wine/` stays until the last version that needs it is removed.

```sh
einrichten.py versions
einrichten.py build
einrichten.py switch 0123456789ab
einrichten.py remove 0123456789ab
```

After a switch Setup says when the shaders have to be prepared again. That is the case only when the shader translator itself changed.
If only the fixes for water and fog are new, or Setup built the ray tracing programs again, it is a small part: the few shaders that changed.
A store without the packed file needs just that file.
When the shaders you have still fit and the workshop can make some of them faster now, Setup says that, too. Until you let it, the game uses
the ones you have.
Setup refuses to work while the game or the shader workshop is running. In this repository
it only adds the files listed in `original.json`, which Git ignores, and it never overwrites one you changed. It also switches on the check
in `.githooks` for this copy, if no other hooks are set: a commit or a push that holds something private is refused.

## Your private folder (optional)

A few parts are not in this repository and never will be. Most people have none of them, and the game is meant to run without. If you have them, they
are in one folder. Setup, the shader workshop and the starter find them there, and `check` names what it found:

```
~/Library/Application Support/WinMac-Hybrid/nur-lokal/
    titel.toml, schattenliste.txt   your own notes about one game; they go before the ones from Setup
    notizen/titel.toml              the title notes for Series X that Setup made, see below
    ersatz/                         your own replacement programs (*.dxil with .views and .interface); a complete set is used as it is
    nativ/bridge.patch.gz           single programs you wrote by hand in Metal, as a patch for tools/macos/metal-bridge.sh
    korrekturen/korrekturen.txt     the fixes for water and fog as a finished data file, see below; then nothing is downloaded for them
    fsr4/                           an FSR 4 runtime (src and build); Setup puts a copy here if a WinMac on this Mac has one, or `amd` loads it
    redstone/                       AMD Redstone, made by `amd`. redstone/amd is what came from AMD, the rest is converted from it;
                                    redstone/neural is only there after `neural`
    original/                       files of the original WinMac you already have; Setup then does not ask to download them
```

| Part | Without it |
|---|---|
| title notes of your own | Setup makes a smaller set: enough for FSR 4, MetalFX and 1440p with Series X. Some savings are off |
| ray tracing programs of your own | Setup builds the 72 programs the original's author publishes, each also in a faster version. Ours has two more, and finer versions of 21 |
| hand-written programs | the versions made on your Mac do the same work; the graphics chip needs 0.7 to 1 ms more per frame (calculated) |
| fixes for water and fog | Setup gets the original's and makes the file from them |
| FSR 4 runtime | MetalFX is used |
| AMD Redstone | MetalFX makes the pictures in between |

Setup never deletes anything in this folder. If something is in the way, it gets a new name with the date, such as
`ersatz.before-20270101-120000`, and Setup says so. If you want replacements built by Setup instead of the ones in `ersatz`, move that folder
somewhere else and run Setup again.

For a second Mac, send this folder there by AirDrop. Setup finds it in Downloads or on the Desktop and asks before it builds anything whether to use it.
Later, choose it with **Private folder…** on the tab **This Mac**, or here:

```sh
einrichten.py private "/path/to/nur-lokal"     # or a folder around it; Apple's toolkit beside it is taken too
einrichten.py private                          # what is in mine?
```

It copies what is missing. Where something differs, it asks which one should count, and the other one is kept under another name. At the end it says
what was found and whether Setup has to run once more. If you copy the folder by hand instead, both "Replace" and "Merge" in the Finder are
fine: your own set goes before the one Setup built. **Never upload it.** `--title PATH`, `--replacements PATH` and `--fsr4 PATH` use folders in
other places and go before this one.

## FSR 4 and AMD Redstone from their makers

```sh
einrichten.py amd      # gets what is missing of the two; the button in the window does the same. With --again both anew
```

This repository has neither AMD's files nor the Metal port of FSR 4, only names, places, sizes and SHA-256 checksums, and the few lines of the port that
our changes to it look for. `amd` asks one question with what, from where, how big and under which licence. Without a yes nothing is loaded.

| What | Where from | Loaded |
|---|---|---|
| FSR 4.1.2 INT8 Lite, the model | AMD's `amd_fidelityfx_upscaler_vk.dll` in the FidelityFX SDK 2.4.0: only the 27,392 bytes of the model | 27 KB |
| The Metal port of FSR 4, crossover-v4.8 | its author's repository ([mfxswitch/omniscale](https://github.com/mfxswitch/omniscale), earlier pikandchute/fsr4-native-macos): 15 source files and three licence texts at a fixed commit | 0.4 MB |
| Its prepared steps as Metal text and its weights | single files out of the ZIP of the same release, which has 39 MB. The text of the steps `pre` and `post` its author made from AMD's Windows driver, which has no open licence | 0.4 MB |
| Redstone (ML Frame Generation 4.0.2) | AMD's `amd_fidelityfx_framegeneration_vk.dll` in the same SDK, and AMD's licence text, which names this file under the MIT licence | 37 MB |
| SPIRV-Cross 1.4.363.0, only if this Mac has none that writes the same text | Khronos' repository at a fixed commit, Apache 2.0, 28 files; built here with the command line tools in 6 to 8 seconds on an M5 Pro | 2.7 MB |

`stuecke.py` loads single pieces and compares each with its checksum. A piece gets its name only when it is complete. What is half there stays in
`geladen`, and the next run goes on there. Nothing that was loaded is ever run, except SPIRV-Cross, which is compiled here from its source.

`fsr4_netz.py` puts the FSR 4 files together the way the port keeps them. From there it goes the same way as a runtime from a WinMac, see the next
section. Compared with WinMac's own copy the weights and tables are the same byte for byte. The steps are Metal text, which macOS compiles on this Mac the
first time. Two faster steps are not in the release for this title; [wide.py](../macos/fsr4/wide.py) makes them from texts that are. If it cannot, Setup says so,
and FSR 4 computes the way its author published it.

`redstone.py` gives AMD's file to `tools/macos/redstone/convert.py`, which writes `redstone.wird`. `tools/macos/redstone/smoke.sh` computes a few small pictures
on the graphics chip, without a window. Only then the folder gets its name, and AMD's file is deleted. `redstone.json` names the checksums of all
files, of our converter, and the chip that did the test. After every run and every update Setup compares them. If the converter is another one now, the
folder is made again from `redstone/amd`, without a question and without a network. If it came from another Mac, the test runs once here. If that
fails, everything else goes on, and Redstone is not offered until the button gets it again.

### Its two networks on the Neural Engine

```sh
einrichten.py neural 2560x1440   # for pictures of this size; "off" removes it
```

HybridMac calls it before the first start with AMD Redstone on an M3 or newer, unless **Redstone on the Neural Engine (experimental)** is off in the window, and the game only uses it with that (`WINMAC_REDSTONE_NEURAL=1`, [tuning.md](../../docs/tuning.md)). `tools/macos/redstone/neural.py` writes both networks once more as five
models for Core ML, from `redstone/amd` and without a network, Xcode or other tools, to `redstone/neural/2560x1440` (11 MB, and what macOS makes of it).
macOS translates them for exactly this chip, and one translation I met was wrong in every second square. So a folder counts only with a test on this chip
and with this build of macOS: `tools/macos/redstone/neural.sh` holds what the Neural Engine makes against what the processor makes of the same numbers. The
result stands in `redstone.json` in that folder. After an update of HybridMac or macOS, and on another Mac, the next run of Setup tests it again, unless the option is off in the window: then the next start with it does. If the
test says no, the graphics chip computes all of it, as it does without this. It says no when the numbers are too far off, when macOS gives a model to the processor instead
(it does that without a word where the Neural Engine of a chip cannot do one), and when a made picture would not even be in time at 15 frames a second. For that both networks run
30 times a second for five seconds, for a chip that rests in between gets slower. What they took then is in `redstone.json` as well, and the game goes by it: in a scene
that is too fast for them the graphics chip makes the pictures.

## FSR 4 from a WinMac on this Mac

A WinMac that has FSR 4 keeps the runtime in `~/Library/Application Support`: in `WinMac` or in `fsr4-native-macos`. If
`nur-lokal/fsr4` is empty, every run and every update looks there. It also copies a runtime there that you once named with `--fsr4`; a folder in any
other place is used where it is. You can also name a folder: the runtime, a WinMac that uses one, or the private folder of another Mac.

```sh
einrichten.py fsr4                     # from the WinMac on this Mac
einrichten.py fsr4 "/path/to/folder"   # from this folder; what was there before gets another name
```

`laufzeit.py` compares the source files with the checksums in `tools/macos/fsr4/build.sh`, copies `src` and the compiled steps of FSR 4.1.2 Lite (up to
5 MB) and lets `tools/macos/fsr4/smoke.sh` calculate six test pictures on the graphics chip, without a window. Only then the copy counts, and the
graphics bridge is built with it. If the test fails, Setup shows its line with the picture and the reason, and everything is finished without FSR 4;
updates do not try that runtime again, `run` does.
`fassung.json` names the runtime a version was built with, so another one means that the bridge is built again.

On an M1 to M4 every build ends with a measurement of a few seconds, also without a window: which of our own ways through FSR 4 are faster on this
chip ([tools/macos/fsr4](../macos/fsr4/README.md)). The result is `fsr4-ways.json` next to the program. If it fails, nothing is lost: FSR 4 then
computes the port's own way.

## The fixes for water and fog

Without them coloured specks can show at the edges of water. They are not ours: the original's author publishes them in one file, with the names of
those who found them ([NOTICE](../../NOTICE)). The file names programs of the game, so this repository contains neither it nor anything out of it.
They belong to the same question as the ray tracing programs. With a yes `korrekturen.py` checks the loaded file, makes
`nur-lokal/korrekturen/korrekturen.txt` from it, and checks that, too. The starter and the shader workshop pass the file on, and the translator
changes only the programs it names.

If you had HybridMac before these fixes came, and once allowed such a download, the update gets the file. It says so and does not ask again. If you
said no, it leaves them out until you run Setup yourself. If Setup never asked you, for example on an M1 or M2, where the ray tracing programs do not
run, the update asks once. Without a network everything goes on without them, and the next update or Setup tries again. Afterwards **Make native**
prepares only the shaders they change, and the game waits for that.

`korrekturen.py check FILE` says whether a data file is in order. A file that is wrong in one place is not used at all. A file of your own is never
replaced.

## The title notes for Series X

With Series X the game chooses its upscaler itself, and by itself it takes its own. FSR 4 and MetalFX get a picture only if our program changes that
choice. For that it has to know where in the game the choice is made. Such places come from the game, so this repository has none of them. The
original's author publishes the ones for this in two files: `title_fixes.rs`, with two fixes for faults of the game itself, and `upscaler.rs`.

A third file makes the game faster with every console. `play-main-mac.sh`, the original's start script, names the one program after which the game
forgets a barrier. Whoever knows it can let the graphics chip wait only where the game asks for it (`WINMAC_METAL_SERIAL_COMPUTE=0`). Without it each
direct step with another program has to wait as well (`direct`). At the sea, on an M5 Pro with Series X and without FSR 4, the graphics chip needed
30.1 instead of 31.6 ms per frame.
Setup only reads this script and never runs it.

Two more are for first person, with every console. `hooks.rs` says where the game chooses its camera and where the number of the view stands, and
`firstperson.rs` which number is the game's own first person. Setup takes only these out of them; the rest of `hooks.rs` is not used.

Two more are for the button symbols in the game's own hints, with every console. The game draws them all from one small movie of its interface.
`run.rs` says where the game asks for the address of a movie and where it looks up a part of its interface by name, so that symbols on the screen can
change too, and `prompts.rs` which symbol of that movie shows which button. Setup takes only that out of them, none of the code and none of the drawings.

The last one is for keyboard and mouse, with every console. W is a step on foot and the gas in a car, but the game only knows a controller, where these
are two different things. `title_controls.rs` says how to get from the player to the vehicle and from there to who sits at its wheel. With that the
driving keys go on and off by themselves; without it the G key does it. Setup takes only the places and numbers out of it, none of the code.

They belong to the same question as the ray tracing programs, and updates handle them like the fixes for water and fog. `notizen.py` checks the loaded
files, reads the numbers in them, makes `nur-lokal/notizen/titel.toml` and checks that, too. If one thing is not as expected, nothing is written. A
`titel.toml` of your own directly in `nur-lokal`, or named with `--title`, always goes first, and Setup then loads nothing.

Our program compares the checksum of your copy of the game with the one in the notes. With another version of the game it refuses them as a whole, says
so in the log, and the game uses its own upscaler. As nothing then names the program that needs a barrier, the order stays `direct`. The notes hold less than
the ones of our test drives, but what they hold is the same as in ours, number for number. The game was run with these notes on 25 Dec 2026, on an M5 Pro
with Series X and FSR 4.

## What works on which Mac

`geraet.py` asks the system and says for every option whether it works here and why; `--proof` shows the evidence for each line, and
`--assume "Apple M2 Max,32,27.2.1"` answers for another Mac. **Only an M5 Pro with 16 GPU cores and 24 GB was ever tested.** For every
other chip the answers follow from the source and from Apple's documents and are marked "not tested".

| | needs |
|---|---|
| HybridMac itself | macOS 27 |
| FSR 4 | macOS 26. An M5 or newer (Apple GPU family 10) computes it fastest |
| AMD Redstone | the same. Before the M5 each picture in between takes much longer |
| Ray tracing in hardware | an M3 or newer (Apple GPU family 9) |
| Series X profile | 24 GB of memory |
| Series S profile | 16 GB of memory |

## How the app talks to it

`run --json` prints one JSON object per line, `art` says what it is, `text` says it in words:

| `art` | What it is |
|---|---|
| `question` | answered with `yes` or `no` on standard input. A question about downloads has their list in `posten` |
| `plan` | the parts that come now, in `teile` |
| `step` | what it does now, and in `teil` to which part that belongs |
| `note` | something worth knowing. With the `id` `gptk`: the file `datei` in Downloads is not Apple's toolkit |
| `you` | something only the user can do |
| `waiting` | nothing goes on without Apple's toolkit |
| `done`, `paused`, `error` | the end. An error names the file with the whole output in `protokoll` |

With `WINMAC_HYBRID_WINDOW=1` somebody sits in front of a window: then Setup waits for the toolkit, takes the path of a chosen file as a line on
standard input, and stops when the app is gone. Without it nobody is there, and nothing waits.

## Tests

```sh
/usr/bin/python3 -I -B tools/einrichten/pruefen/test_einrichten.py
/usr/bin/python3 -I -B tools/einrichten/pruefen/test_stuecke.py        # loading single pieces, with a small server on this Mac
/usr/bin/python3 -I -B tools/einrichten/pruefen/test_amd.py            # FSR 4 and Redstone from their makers, with the same server
/usr/bin/python3 -I -B tools/einrichten/pruefen/test_korrekturen.py    # the file with the fixes, on a made-up source
/usr/bin/python3 -I -B tools/einrichten/pruefen/test_notizen.py        # the title notes, on two made-up sources
/usr/bin/python3 -I -B tools/einrichten/pruefen/test_install.py        # the line in the README, with stand-ins for everything it would install
```
