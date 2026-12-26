# Windows 98 legacy PC port (`legacy-pc-port`)

The `legacy-pc-port` branch is a separate compatibility fork of the true PC port
for Windows 95/98/Me. It compiles the same `game/src` PS1 source and uses the
same save/demo/memory-card code; only the host platform layer changes.

## What is different

- Built with the [rust9x](https://github.com/rust9x/rust) `i686-rust9x-windows-msvc`
  toolchain, whose standard library targets Windows 9x. The executable imports
  only `USER32`, `GDI32`, `KERNEL32`, `WS2_32` and `MSVCRT` (all present on a
  stock Windows 98 SE install). No UCRT, SDL2 or OpenGL is needed.
- `voxide-host/src/win98.rs` replaces `pc/src/sdl.rs`: one Win32 GDI window
  showing the PS1 software renderer framebuffer with `StretchDIBits`, Win32
  keyboard/mouse input and event pump, and a silent `Mixer` stub for now.
- The window and renderer default to the faithful **PS1 software renderer at
  320x240**, scaled 2x to 640x480 on an 800x600 desktop. The default PC
  resolution multiplier is 1 and geometry correction is off.
- Default card and settings files live next to `VOXIDE.EXE`
  (`memorycard.mcd`, `settings.conf`), unless `VOXIDE_CARD` / `VOXIDE_CONFIG` is
  set. Assets are found in `assets\` next to the executable (or
  `VOXIDE_ASSETS`).
- Gamepad, audio, the F2 OpenGL renderer and the agent socket remain optional
  later work; keyboard/mouse gameplay, saves, demos, the PS1 UI and the
  software renderer are the supported core.

## Build

You need:

1. A linked `rust9x` toolchain (`rustup toolchain link rust9x <extracted rust9x>`).
   Prebuilt Linux toolchains are published at
   <https://github.com/rust9x/rust/releases>.
2. 32-bit MSVC import libraries in a folder containing `KERNEL32.LIB`,
   `USER32.LIB`, `GDI32.LIB`, `ADVAPI32.LIB`, `WINMM.LIB`, `WS2_32.LIB` and
   `MSVCRT.LIB` (for example a VC98 / Platform SDK `Lib` folder). Set
   `VOXIDE_WIN98_LIBS` to that folder (the script also checks a couple of
   common local locations).

From the repository root:

```bash
./pc/win98-build.sh
# -> pc/target/i686-rust9x-windows-msvc/release/voxide-pc.exe
```

Then copy the executable as `VOXIDE.EXE` next to the repo's `assets\` folder
and a writable `memorycard.mcd` (or use an empty folder and let the game create
it). `docs/WIN98.md` is also included in the staged Windows 98 folder as
`README.txt`.

## Runtime notes

- Tested under Wine with the Win9x import set; on Windows 98 SE it uses the
  PS1 VOXS v26 card format unchanged (the 1.1.3 test save card works).
- The software renderer runs on the CPU and presents through GDI. If the VM
  desktop is 800x600 the default 2x window is 640x480 plus borders; `--scale 1`
  gives a 320x240 window, and `--scale N` up to 16 is accepted.
- Audio is currently silent (`Mixer.ok = false`) to keep the first port free of
  WinMM/SDL audio dependencies; adding waveOut output is the next optional
  step.

## Benchmark mode

For VM performance tuning, run:

```bat
PERF.BAT
```

or `VOXIDE.EXE --benchmark 600 --scale 2 --perf-file C:\VOXIDE-PERF.TXT`.
`--benchmark N` enters a deterministic seed-42 world, renders 60 warmup
frames plus N measured frames uncapped with the PS1 software renderer and GDI
presentation, writes `avg_ms`, `fps`, `min_ms`, `max_ms`, framebuffer/window
sizes to the report, and exits. `PERF.BAT` and `PERF-README.txt` are included
alongside `VOXIDE.EXE` in the staged Windows 98 folder.
