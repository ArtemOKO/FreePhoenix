# Measurements

Only numbers that were really measured, with the way to repeat them.

## 2026-12-17, stage 2, memory with pictures

Drawn by the processor (Mesa lavapipe) on a virtual KWin screen, because the
graphics card had stopped several times that day (Xid 62, other programs too). So
these numbers compare only with each other. One run each of the scrolling example,
with 10 000 messages, 1000 pictures and 400 cards:

| Limit for decoded pictures | 64 MB | 32 MB |
| --- | --- | --- |
| Highest PSS | 294 MB | 246 MB |
| of it the heap | 107 MB | 75 MB |
| of it memory of the graphics driver | 86 MB | 74 MB |
| Frame time, median, up and down | 16.79, 16.79 ms | 16.78, 16.78 ms |
| Frames over 34 ms, of 4269, up and down | 107, 113 | 100, 109 |

It is not a leak: the memory grows for about 15 seconds and then stays the same.
Every picture is there twice, once in our cache and once for drawing, so the limit
counts more than double. It is 32 MB now.

Not measured: the same with the graphics card and the limit of 32 MB.

## 2026-12-17, stage 2, pictures

Only a comparison: other programs kept the computer and the graphics card busy, so
these frame times cannot be compared with the ones below. The code before pictures
and the code after them ran in turn, two runs each, with the same messages:

| Frame time, median | Up | Down |
| --- | --- | --- |
| Before | 10.93, 11.76 ms | 9.71, 11.07 ms |
| After | 11.65, 11.44 ms | 11.10, 10.96 ms |

With an avatar for everybody, a picture in every tenth message and a card in every
25th, one run had 10.65 ms up and 8.74 ms down; without those pictures and cards it
had 10.84 and 9.35 ms in the same minutes. So pictures did not make scrolling
slower. The highest PSS with pictures was 380–386 MB in five runs. That is much
more than the 144 MB of stage 1; the section above says why. The limit was 64 MB
then. The executable is 55 MB.

## 2026-12-17, stage 2, markdown and replies

The same computer and the same way as in stage 1, but two of seven messages have
markdown and one of eleven is a reply. Five runs:

| | Up | Down |
| --- | --- | --- |
| Frames | 3125 | 3125 |
| Frame time, median | 11.45, then 6.07 four times | 6.07–6.09 ms |
| Frame time, 99 % | 20.81, then 12.11–12.21 ms | 12.14–12.76 ms |
| Frame time, worst | 70.30, then 12.42–14.87 ms | 16.89–19.60 ms |
| Frames over 17 ms | 138, then 0 four times | 1, 0, 0, 1, 3 |

The first run right after the build was slow on the way up, the cause is not
known. The others are as fast as in stage 1.

## 2026-12-16, stage 1

The same computer, Wayland, 165 Hz screen. Binary from `cargo build --release`.

Scrolling through 10 000 messages from the last to the first and back, 240 pixels
per frame, two runs:

| | Up | Down |
| --- | --- | --- |
| Frames | 2660, 2660 | 2660, 2660 |
| Frame time, median | 6.24, 6.15 ms | 6.06, 6.08 ms |
| Frame time, 99 % | 13.58, 13.13 ms | 12.26, 11.94 ms |
| Frame time, worst | 22.24, 26.02 ms | 22.21, 20.46 ms |
| Frames over 17 ms | 6, 3 | 1, 2 |

At 165 Hz a frame lasts 6.06 ms, so the usual frame is on time and about one in a
hundred is late by one. The highest PSS during the runs was 144 MB. These are
real views with made-up messages and without pictures.

How: `cargo run --release -p freephoenix-ui --example scroll`.

Start and sign-in form:

| | |
| --- | --- |
| First frame, median of 20 | 130 ms |
| First frame, range | 116–163 ms, the first start after the build 412 ms |
| Memory, RSS / PSS / private dirty | 290 / 128 / 41 MB |
| CPU while idle, 3 runs | 1.9–2.0 % of a core, a text cursor blinks |
| Executable | 51 MB |

The executable was 31 MB in stage 0. The network code, mostly the parsing of
Discord's data, SQLite and the keyring came in since then. Full link-time
optimization saves only 3 MB and nearly triples the build time, so it is off.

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
- A real account with many servers.
- The official client on the same computer. Until then there is no basis for
  saying that FreePhoenix is lighter or faster.
