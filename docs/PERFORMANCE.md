# Measurements

Only numbers that were really measured, with the way to repeat them.

## 2026-12-16, stage 0, empty window

Arch Linux, KDE (KWin 6.8.4), Intel Core i7-13700HX, NVIDIA RTX 4060 Laptop with
driver 580.196.11. Binary from the Arch package, version 0.0.1.

| | Wayland | XWayland |
| --- | --- | --- |
| First frame, median of 20 | 126 ms | 145 ms |
| First frame, range | 114–165 ms | 127–175 ms |
| Memory, RSS | 270 MB | 275 MB |
| Memory, PSS | 116 MB | 121 MB |
| Memory, private dirty | 58 MB | 59 MB |
| CPU while idle, 3 runs | 0.2–0.7 % of a core | 0.7–0.9 % of a core |

The executable is 31 MB, the Arch package 13 MB.

These are warm starts. The first start after a build took 380 ms. RSS counts
files shared with other programs, such as the graphics driver, in full; PSS
divides them between the programs that use them.

How: `freephoenix --smoke-test` prints the time from the start of `main` to the
first frame. Memory is from `/proc/<pid>/smaps_rollup` 20 seconds after the start,
with the window open and no input.

## Not measured yet

- Windows.
- Scrolling through 10 000 messages: there is no message list before stage 1.
- The official client on the same computer. Until then there is no basis for
  saying that FreePhoenix is lighter or faster.
