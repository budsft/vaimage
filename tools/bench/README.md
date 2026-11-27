# vaimage vs feh vs Gwenview

`compare.py` measures each viewer under the same conditions:
- **startup:** time from exec to the first frame that shows the image
- **navigation:** time from a "next" request to the next image's first frame, stepping at a human pace
- **memory:** RAM (USS / PSS / RSS) and VRAM

## Run it

```sh
cargo build --release
cargo run --release --manifest-path tools/gen-testdata/Cargo.toml -- /tmp/vaimage-data
tools/bench/compare.py all --data /tmp/vaimage-data --screen 1920x1080 --feh-xinerama 1
```

A full run takes about 15 minutes, and the viewers take over the screen while it runs. Use a Wayland session with the
screen unlocked. A locked Plasma session stops Wayland clients after one frame.

Results (raw JSON per run and the logs) go to `--out`, or to a new temp dir.
`compare.py summary --out DIR` prints the tables again.

| Option | Meaning |
|---|---|
| `--set big\|small\|both` | 24 MP photos (`big/`), 1600×2400 pages (`small/`) |
| `--apps vaimage,gwenview,feh` | Which viewers to run |
| `--runs N` / `--nav-runs N` / `--steps N` | Startup launches per app; navigation sessions per app; steps per session |
| `--interval S` | Seconds between navigation steps (default 1) |
| `--screen WxH` | Seed vaimage's remembered screen size (device pixels), as after a first normal session |
| `--feh-xinerama N` | Xinerama head feh uses. Pick the monitor the Qt apps go fullscreen on (their primary output) |
| `--no-warmup` | Skip the discarded first launch per app. A first launch with empty caches compiles shaders and is slower |

Needs python-gobject (for D-Bus), a C compiler with libX11 headers (for the feh shim), and `nvidia-smi` if you want VRAM.

## How it measures

- **Isolated config.** Every app runs fullscreen with its own throw-away `XDG_CONFIG_HOME`/`XDG_CACHE_HOME`/`XDG_DATA_HOME`.
  `kdeglobals` is copied in so theme and platform settings match the session. Your recent files and thumbnail caches stay
  untouched.
- **vaimage** runs with `-f --bench N --bench-interval MS`. Bench lines carry a wall-clock stamp of `frameSwapped`, and the
  script lines that up with the Wayland commit of the same frame.
- **Gwenview** runs with `WAYLAND_DEBUG=client`. The script parses `wl_surface.commit` on the toplevel surface. A window title
  that contains the image size (`6000x4000`) marks the moment a document is loaded, and the first commit after it is the
  first image frame. Gwenview then fades the image in; "settled" is the end of that burst of frames. Steps go through
  Gwenview's D-Bus action `/gwenview/MainWindow_1/actions/go_next`.
- **feh** is X11 only. `xtime.c` is an `LD_PRELOAD` shim that timestamps `XClearWindow`, which is how feh shows a new
  pixmap. Steps are `SIGUSR1`, feh's "next image" in slideshow mode.
- **Memory** is summed over the app's process tree, sampled every 50 ms:
  - **USS** (private memory) is the fair comparison, because RSS counts shared libraries in full. On NVIDIA systems that
    includes large driver libraries.
  - "open" is sampled before the first step; "end" is after the last step.
- **VRAM** is per-process GPU memory from `nvidia-smi`.

## Caveats

- **Warm cache.** Files are read from the page cache. Dropping it needs root, so there are no cold-disk numbers.
- **feh under XWayland.** On mixed-DPI desktops XWayland may give X11 apps a canvas scaled to the largest output scale.
  feh then renders more pixels than the Qt apps do on the same monitor.
- **Frame detection.** Gwenview's "first frame" is the first commit after its title shows the image size, and feh's is
  the first `XClearWindow` after the request. Both are accurate to about one frame.
- **Background load** (other GPU users, compositor effects) adds noise. Startup runs interleave the apps so drift hits
  all of them alike.
