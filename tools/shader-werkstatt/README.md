# Shader workshop

A Windows game brings its shaders in a form no Mac can run. The workshop turns the shaders of **your own copy of the game** into
programs for **the graphics chip of this Mac**, improves them and prepares the pipelines, so the game does not have to do it while you
play. In the starter it is the tab **Shaders**; in a terminal:

```sh
/usr/bin/python3 tools/shader-werkstatt/werkstatt.py trial     # a small sample first: does it work here?
/usr/bin/python3 tools/shader-werkstatt/werkstatt.py all       # everything
/usr/bin/python3 tools/shader-werkstatt/werkstatt.py status
```

This repository contains only the tools. It contains no shader, no list of shaders and nothing taken from a game, and it must stay that
way: the workshop refuses to write into a Git folder, needs no network, and nothing it makes is meant to be passed on. Another Mac makes
its own.

## What happens

| Step | What it does | Can be stopped |
|---|---|---|
| Reading the shader pack | lists the pipelines the pack in the chosen game folder describes; the folder is only read | yes |
| Translating shaders | our translator turns every program into DXIL | after every program |
| Converting for this graphics chip | Apple's Metal Shader Converter, from your own Game Porting Toolkit, turns them into Metal code | after 4,096 pipelines |
| Improving shaders | our optimizers rewrite the Metal code so that it computes the same with less work. A rule that is not safe at one place of a program is left out there; LLVM checks every file, and a file that fails any check keeps its original | after 200 files |
| Preparing pipelines | Metal compiles every pipeline for exactly this chip and macOS and writes an archive | after 2,048 pipelines |
| Checking | loads every pipeline again; each one must come from the archive | yes |
| Finishing | puts the finished store in place in one move; until then the previous one stays | |
| Packing shaders | writes the translated programs once more, into one file beside the store | yes, it starts over |

Ctrl+C stops at any time. The next call goes on where it stopped; only the block it was working on is done again. A finished step runs again
only if something it depends on changed: the game's pack, our translator, Apple's converter, the optimizers, macOS or the chip.
After a macOS update only the last four steps are needed.
On an M3 or M4 the option **M3/M4 Experimental Shader Speedup** counts too: almost every shader is another one with it. Turning it on makes a second set, which takes as
long as the first one and up to 6 GB more (calculated). Both sets stay side by side, so turning it off, or on again, needs no work.
A new version of HybridMac reads the list of pipelines again, about 15 seconds, and makes only what is new in it. Until then `status` and the
starter say that this version may know more.

**When a new version has better optimizers**, the shaders you have still fit, and the game goes on using them. `status` and the starter say that the
workshop can make some of them faster now, and how long that takes at most. It improves every file again, but builds only the pipelines whose files
come out different: what comes out as before was checked before, and its pipelines are still in the archive. If more than a third of the files are
different, it begins a new archive, so that the store does not keep pipelines nobody asks for. The finished store changes only in the last step.
If you have two sets because of **M3/M4 Experimental Shader Speedup**, the workshop makes only the one in use. The other has to be made again when you switch to it.
A new rule can bring a new test for the graphics chip. Then all of these tests run once more first, 1 min 26 s on the Mac described below (measured).

**Fixes for water and fog.** Setup can put a file with fixes for a few programs into your private folder
([../einrichten/README.md](../einrichten/README.md)). A program with a fix is another program: it gets files, pipelines and marks of its own, and
those without the fix stay beside them. So on a Mac that is ready only these few are made, `status` says that a small part is missing, and
**Go back** to a version that does not know the file still finds everything. If one of the fixes changes later, only its program is made again.

**Ray tracing programs that Setup built again.** The same goes for them. A new version can build these programs differently. Setup then notes in the
new set (`gebaut.json`) which set the prepared shaders belong to. The workshop compares the two file by file, and only the programs that differ are
prepared again. A set of your own has no such note: if you change a file in it, every shader counts as changed, as before.

**Programs the next work need not wait for.** The graphics bridge can let the work behind a drawing pass begin early if no pixel program of that pass
writes memory (`WINMAC_M4_SHADOW_OVERLAP`). `werkstatt.py overlap` finds such programs with a rule, among those this Mac has translated already, and writes
their list beside the store. The rule reads what a program is able to do. It cannot see what two programs do to the same memory, and somebody has to
look at that once. So the starter uses a list only if its checksum is in `ueberlappung.py`: the same version of the game gives the same list on every
Mac. One is in there, so `all` makes the list at the end, and another version of the game simply waits as before. On an M3 or M4 the starter does not
use it yet, and `all` does not make it: the graphics chip of some of these Macs hangs in the game, and nobody has played with the list there.
`ueberlappung_chips.py` says so to both. If a later version turns the list on there, the next `all` makes it.

**The packed file.** While the game runs, our program would keep every translated shader it has used in memory. `code.pack` holds the same bytes: it finds
them there, uses the file and gives its own copy back. When memory gets tight, macOS can simply drop what it has read of a file; the memory of a program it
has to compress or write to the disk. In one mission with our own test version such a file kept 395 MB out of the game's memory (measured on an M5 Pro
with ray tracing). In three shorter drives with only what everybody has, the game used 375 to 416 MB of translated shaders (calculated from their logs).
Nobody has measured the file the workshop makes in the game yet. Without ray tracing the game uses fewer shaders, how many was not measured. The file itself
takes 1.1 GB on the disk, because it holds all shaders of the store and not only those of one drive. With both sets of **M3/M4 Experimental Shader Speedup** it is
about 2 GB (calculated), the most our program reads.

An entry is used only if every single byte is the same. So a pack that does not fit saves nothing, but it can never put a wrong shader into the game. The
starter finds the file without a setting. A new store deletes the pack of the one before, and one that is only half written never gets the name. If nothing
but this file is missing, for example because the store was finished before this step existed, `status` says so, and `all` makes only the file. It takes
BLAKE3 from Homebrew's LLVM, which the optimizers use anyway. If that fails, or if less than 2 GB would stay free on
the disk, a note says why, and everything else is ready all the same.

## When the game waits

If everything was ready on this Mac once, and now shaders are missing that the game would otherwise make while you play, the starter starts the game only after
`all`. `status` says so, with the reason and how long it takes. The decision falls in one place, `pflicht()` in `werkstatt.py`:

| What is missing | Does the game wait? |
|---|---|
| everything, because nothing was ever ready here | no, the window only recommends it |
| everything, because macOS, our program or the game changed | yes |
| the other set of shaders, because somebody switched **M3/M4 Experimental Shader Speedup** | yes, until it is switched back or the set is made |
| the shaders for hair, leaves and fences, which this version makes in another way: with an instruction of the chip from the M3 on, one layer after the other on an M1 and an M2 | yes: the old ones can stop the graphics chip. Not for the trial `atomic64` on an M2 |
| only programs with a fix, or ray tracing programs that Setup built again | yes |
| nothing, but better optimizers could make some faster | no |
| only the packed file, or pipelines that no version before knew | no, also not if somebody began to add them and stopped |
| what a trial makes in another way (`./Start.command trial`) | no |
| the intermediate files in `werkstatt/`, because somebody deleted them | no, the finished store is still good |

Stopping it is no way around that, and a full disk is none either: then `status` says how much space it needs, how much is free and how much more has to be. If
Setup can put it right, for example a converter that does not load, it says that.

Only when `all` or `warm` stops twice in a row with an error of ours does the game start without it, and a sentence says so. Each run puts a note into
`werkstatt/gescheitert-*.json` before it begins. It takes the note away again if you stopped it, if the disk was full, or if something else was running, and a
good end removes all of them. So a crash counts, too. Another version of HybridMac or macOS counts from the start. An error that Setup can put right counts only
if Setup has run since and it came back. The number is `FREI_NACH = 2` in `werkstatt.py`; with `0` there is no exception. Where the workshop may not write into
`werkstatt/`, for example after a call with sudo, it cannot count anything. Then the game starts, too.

**What stands still ends by itself.** If our program says nothing for 15 minutes, the workshop ends it and looks for the pipeline it was at. That takes a minute for each
step of the search, and the pipeline is left out. If a helper process dies while it improves shaders, the work ends at once with a sentence. While it works, the Mac does
not fall asleep; only the display may go off.

**How much space it needs.** The first time 15 GB have to be free. After that it is what the open steps still write here, and what has to stay free beside them:
2.3 GB where a few programs are missing, 2.6 GB for hair, leaves and fences, 4.4 GB after an update of macOS, and 7.8 GB where everything is made again
(calculated for the 31,161 pipelines on an M5 Pro, from what the steps wrote there). Versions up to 2026-12-28-4 asked for 8 GB every time.

## How long it takes

Measured on one MacBook Pro with M5 Pro (15 processor cores, 16 graphics cores, macOS 27.2.1), at low priority and with other work running
beside it:

| Step | Time |
|---|---|
| Reading the shader pack | 14 seconds |
| Translating shaders | 3 min 40 s for 25,889 programs |
| Converting for this graphics chip | about 5 minutes for 26,903 pipelines |
| Improving shaders | 6 min 45 s for 13,040 files |
| Preparing pipelines | 9 min 20 s for 26,890 pipelines |
| Checking, finishing | 1 min 20 s |
| Packing shaders | 9 seconds for 23,605 programs, new since then |
| Listing the programs the next work need not wait for | 39 seconds for 25,889 programs, new since then |

Together about 27 minutes. The finished store takes about 4 GB, the packed file 1.1 GB more, and with the intermediate files it is about 7 GB. No other
Mac was measured.
Where everything is ready but the programs with fixes for water and fog, the rest took 1 min 24 s, measured once with nothing running beside it.
For the ray tracing programs alone it was not measured yet.
Making the shaders for hair, leaves and fences once more took 6 minutes and 0.2 GB, measured once. `status` says "at most" there, and about 10 minutes, because
how many pipelines stay the same shows only on the way. On an M1 and an M2 it is the same work, but a slower chip takes longer (not measured). `status` counts with the
speed of the Mac it runs on.
Where only the packed file is missing after an update, `all` took 28 s: 18 s to read the list again and 9 s to pack.

The list had 26,903 pipelines then, now it has 31,161. A new setup should take about one and a half to two minutes longer for that (calculated). It
should not need more space: pipelines that share a program now lie in one archive, which made a block of 2,048 pipelines 40 percent smaller (measured
for one block, calculated for the whole store).

A store that is already finished gets the new ones added. On the same Mac Metal had to build 2,887 pipelines for that, and the store grew by 0.32 GB
(measured). With only two threads and other heavy work beside it that took 15 minutes. With all threads it should take about four, because every
pipeline is checked again (calculated).

While it works, every line says how much time is left, calculated from the last 45 seconds. `status` says it after a stop, as soon as the
steps that are left were measured once on the same Mac. A sample (`trial`) is too small for that.

## Where everything is

```
~/Library/Application Support/WinMac-Hybrid/speicher/<graphics chip>/
    Warmcache/     the finished store; the starter copies it for each session
    code.pack      the translated programs of the store in one file, which saves the game memory
    werkstatt/     intermediate files and logs; `werkstatt.py tidy` deletes what is not needed any more
    beweis.json    what was proven about the optimizers on this chip (`gleich.json`: about its compiler)
    overlap.txt    the list `werkstatt.py overlap` makes
    tempo.json     measured speeds of this Mac
```

One folder per graphics chip: pipelines of an M5 Pro are useless on an M5 Max, so nothing is shared between them.

## What the optimizers may do

`optimierer/` rewrites the converted Metal code. Every rule was written once, for all programs: nothing in here knows a single shader.
Some rules rely on how the graphics chip treats zeros, tiny numbers and values that are no number. `beweis/beweis.m` checks exactly that on
**your** chip first, with small calculations of its own and where possible for all 4,294,967,296 numbers there are. One rule relies on two ways of
reading a buffer being the same instruction: `beweis/gleich.m` builds small programs of every kind both ways on your Mac and compares the finished
machine code. A rule that is not proven here is not used here. `rezepte.json` says which steps run for which kind of program.

One rule changes how a program works out the address of a value in a buffer, so that neighbouring values are read together. For every value inside a
buffer that is the same address. For a number like -1, with which programs mark "nothing here", it is not: the program would read somewhere else
beside the buffer than before. So the rule stays away from every place where a program writes through such an address, and from every place whose number
the program sets to -1, compares with -1 or asks for its sign, there or anywhere else (`optimierer/adrwache.py`). A number that went to another thread
or through memory of the group in between still counts. The rule may still change such a place when the difference cannot happen: the number can never
be negative, or the program reads there only after it has ruled "nothing" out itself, or it is memory that threads of a group share, where Direct3D
gives no meaning to a wrong address. A loop over the bits of a mask is a common case: our translation puts in -1 for an empty mask, but then the loop
has already ended. One such place used to keep a whole program from the newer recipe. Now only the place is left out, and the rest of the program gets
everything.

Buffers with a number format can hold whole numbers or numbers with a point. Only the description of the buffer says which, so our translation asks
before every reading and has both ways in the program. The rule in `irraute.py` keeps one of them, where both read the same place and do nothing else.

A program that calculates carries a mask along that says which threads work at the moment, and puts it into every comparison again. The rule in
`irmaske.py` leaves it out where it holds already.

One rule runs on M1 to M4 only (`irgrenze.py`). For these chips Apple's converter asks before every access to a plain buffer whether the buffer is long
enough, and reads nothing at address 0 if it is not. For an M5 it never does that. All these questions fill the registers of large programs. The rule
takes the question away where the program only reads and the distance is a number that stands in the program, at most 64 KB. Every calculated distance and
everything that writes keeps its question. The difference: if a buffer is shorter than such a fixed distance, the program gets what lies behind it instead
of nothing, as it always does on an M5. Shaders the game makes on its own while it runs keep all questions.

Four rules are for programs that draw. Each one looks at a place first and leaves it alone where it cannot show that everything stays the same:

- **The number of the first thread** (`irspur.py`). A console calculates some things once for a whole group of threads, and its programs ask for "the
  number of the first thread" to do so. A Mac has to look for that thread and pass its number around. Where all threads that run together have the same
  number anyway, the question goes.
- **Empty triangles** (`irnetz.py`). A program that makes triangles gets a place for each of up to 128. Our translation first puts an empty triangle into
  every place and the real one over it. Where each thread that counts is sure to write a real one, the empty one goes.
- **Numbers that are the same for a whole drawing command** (`irfest.py`) are read once before it instead of by every thread again. Only in programs that
  write to no buffer, and only where the first thread of every group reads the same address anyway.
- **Numbers cut to 16 bits** (`irhalb.py`). No Mac can cut towards zero, so our translation does it in about 25 steps. The chip's own conversion and one
  step back give the same number. `beweis.m` checks that for all 4,294,967,296 numbers on your chip.

## What the workshop cannot do

- **27 programs we rewrote by hand** for our own test version are not here, because they came from reading single shaders of the game. Without
  them the graphics chip needs 0.7 to 1 ms more per frame on an M5 Pro (calculated from small tests and the share each program has in one
  outdoor scene; not measured in the game). A private folder can hold them ([../einrichten/README.md](../einrichten/README.md)). A later step is meant to produce such versions on your own Mac. Its place is prepared (`nativ.py`).
- **Ray tracing** uses 64 replacement programs, and 8 more replace ordinary ones. They are not here for the same reason. Setup builds them on your Mac from the
  source the original's author publishes ([../einrichten/README.md](../einrichten/README.md)); without them ray tracing stays off.
- **Both settings of ray tracing** at once. It prepares for ray tracing where this Mac can do it and the replacements are there, otherwise without. If you
  switch ray tracing off, the game makes the programs that differ (at most 74) when it first needs them. No other option in the starter changes a shader,
  only **M3/M4 Experimental Shader Speedup** on an M3 or M4, see above.
- **Every pipeline** cannot be known in advance. The pack describes about 28,000. For 31 of them it lacks a shader or this version cannot name a state,
  and Apple's converter refuses 13 more; the others are all prepared. The game also draws with the same shaders in ways the pack does not describe.
  The three we saw most often are prepared too: the scene's surfaces in a shadow map that keeps their colour, masks that add up, and glass that tints
  what is behind it. One drive on an M5 Pro began with an empty archive, so Metal had to build all 2,899 pipelines the game asked for. All but 21 of
  them are in the workshop's archive now. 19 of those belong to a library of the game that lies beside the pack: it creates them at the start, but in
  five other drives none of them was used. What is still missing the game makes when it first needs it, and the starter keeps it for the next time.
- **Counted by name** about a fifth of a drive's pipelines seems to be missing. Most of those are there: the game draws shadows with half the depth
  bias the pack lists, and our name for a pipeline contains the bias. Metal gets the bias with every draw instead, so for Metal both are one pipeline.
- **Settings for single programs.** In our test version more than 300 of 15,911 files had settings of their own, chosen one by one. Here one rule for all large
  compute programs takes their place (`large_from` in `rezepte.json`). Judged by Apple's compiled code it reaches about three quarters of the same gain; the
  rest is worth about 0.1 ms per frame on an M5 Pro (calculated, not measured).
- **What it brings** in the game was measured once, on an M5 Pro: the careful recipe saved 1.1 to 1.3 ms of graphics time per frame. The newer recipe
  should save about 0.3 ms more, which is calculated and not proven in the game. On any other chip nothing was measured.

## For other programs

With `--json` every line is one object: `{"v":1, "art":..., "text":...}`.

| `art` | meaning | more fields |
|---|---|---|
| `progress` | at most twice a second | `schritt`, `name`, `fertig`, `gesamt`, `rest_s` (seconds or null); only `schritt` for the list at the end |
| `note` | something worth reading | `schritt` |
| `done` | finished | `sekunden`, or `checksum` after `overlap` |
| `paused` | stopped by the user, can continue | |
| `error` | the reason in one sentence | |

`status --json` prints one object: `gpu`, `laeuft`, `bereit`, `klein`, `schneller`, `ungelesen`, `ungepackt`, `fertig`, `gesamt`, `text`, `ordner`, `schritte`,
`noetig`, `warum`, `hilft`, `platz`, `fassung`, and `rest_s` once the speeds are known. `klein` is true when only the programs with fixes are missing, or only the packed file; then `ungepackt` is true, too.
With fixes missing `fertig` is null until the shader pack has been read again.
`schneller` is true when everything is there and fits, but an earlier version with other optimizers made it. `hoechstens` beside `rest_s` says that it may take
less: how many pipelines stay the same shows only after the files are improved. `ungelesen` is true until this version has read the pack: what is ready
stays ready, but there may be more.
`noetig` is true when the game waits for `all`, and `warum` is the sentence for the player. If `noetig` is false and `warum` is not empty, it says why the game
starts although shaders are missing. `hilft` names what the player has to do first: `platz` (then `platz` has `braucht`, `frei` and `fehlt` in GB) or `setup`.
`fassung` stands for the version of HybridMac and macOS all this is about.
Exit codes: 0 finished, 1 error, 3 stopped, also when the Terminal window was closed. The workshop holds `werkstatt/sperre` and the starter's `starter.lock`, so it never runs next to the game.

## Files

| | |
|---|---|
| `werkstatt.py` | the steps, status, stopping and continuing |
| `kern.py` | places, settings, and the call of our program under Wine: without a window, without network, writing only into the workshop folder |
| `gruende.py` | why our program refused pipelines, from its log, in plain words and with what to do |
| `verbessern.py`, `rezepte.json`, `optimierer/` | the optimizers |
| `schritte_aus.py` | leaves out some of their steps while `./Start.command trial rules` or `as-before` is on |
| `ueberlappung.py` | which programs the next work need not wait for |
| `ueberlappung_chips.py` | on which graphics chips the game uses that list |
| `packen.py` | writes `code.pack` |
| `beweisen.py`, `beweis/` | the checks on the graphics chip |
| `pruefen/` | tests; they need no game, no Wine and no graphics card |
