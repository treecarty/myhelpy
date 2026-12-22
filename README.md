# MyHelpy

A tiny desktop pet written in Rust, for Linux (Wayland) and Windows. On Linux it uses
`wlr-layer-shell` (niri, sway, Hyprland, river, labwc...) and software rendering through `wl_shm`.
On Windows it uses transparent always-on-top windows. No GPU stack, no GTK, no Qt.
The sprites are built into the binary.

## Build and install (Arch)

    sudo pacman -S --needed rust base-devel   # skip if you already have these
    cd myhelpy
    ./install.sh

It also needs `libxkbcommon` and `pkgconf` (both come with niri / base-devel).
`install.sh` builds, installs to `~/.local`, adds "MyHelpy" to the app menu, and removes
the old `helpy-pet` version if you had it.

## Build and install (Windows)

1. Install Rust and the C++ build tools (one time), in PowerShell:

       winget install Rustlang.Rustup
       winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"

   Then close and reopen PowerShell.
2. In the `myhelpy` folder:

       powershell -ExecutionPolicy Bypass -File .\install.ps1

   Add `-Startup` to also start it with Windows. It installs to `%LOCALAPPDATA%\MyHelpy`
   and adds "MyHelpy" to the Start menu. Settings and messages are in `%APPDATA%\myhelpy`.
3. Remove it with `.\uninstall.ps1`. Stop it with Settings -> Quit, `myhelpy --quit`, or Task Manager.

Windows notes: he walks on top of the taskbar (the work area), "Monitor" cycles your displays,
and "Above fullscreen" does nothing there (he is always on top, but exclusive-fullscreen games
cover everything).

## Controls

- Left click: dance and say something
- Left click and drag: pick him up
- Right click: jump
- Middle click: Settings

## Settings (middle click)

Everything below is also a command-line flag. Settings are saved in `~/.config/myhelpy/config`.

| Setting             | Flag                          |
|---------------------|-------------------------------|
| Float               | `--float` / `--no-float`      |
| Walk around         | `--no-walk`                   |
| Speed               | `--speed 1.5`                 |
| Opacity             | `--opacity 80`                |
| Size                | `--scale 0.6`                 |
| Floor height        | `--bottom 40`                 |
| Above fullscreen    | `--overlay`                   |
| Mouse dragging      | `--no-drag`                   |
| Talk when clicked   | `--no-talk`                   |
| Chat bubbles        | `--no-bubbles`, `--bubble-secs 90` |
| Water reminders     | `--no-water`, `--water-mins 30`    |
| Monitor             | `--output DP-1`               |

Other flags: `--reset` (default settings), `--quit`, `--version`, `--help`.

Buttons: **Edit messages** (add / edit / delete what he says), **Say something**,
**Place him** (click anywhere on screen to put him there), **Quit**.

Messages live in `~/.config/myhelpy/messages.txt`, one per line.

## Start with niri

Add to `~/.config/niri/config.kdl`:

    spawn-at-startup "myhelpy"

If `myhelpy` isn't found, use the full path: `"/home/YOURNAME/.local/bin/myhelpy"`.

## Stop / uninstall

`myhelpy --quit`, or `pkill myhelpy`, or Settings -> Quit. To remove it: `./uninstall.sh`.

## Windows that float (Linux / niri)

Settings, Chat, Timer, Permissions and the message editor are normal windows (app-id `myhelpy`,
titles "MyHelpy Settings", "MyHelpy Chat", ...), not overlays. They have a fixed size, so niri
opens them floating by default; move them with the usual niri keys or mouse binds. To force
floating (or tiling) for all of them, add a window rule to your niri config:

    window-rule {
        match app-id="^myhelpy$"
        open-floating true
    }

The pet and his speech bubble are still overlay surfaces. A window needs keyboard focus to type:
click it first if niri didn't focus it.

## Music, timer and chat (Linux)

**Music reaction.** He dances to whatever your speakers play. It listens to the default
output through `parec` (package `libpulse`, or `pipewire-pulse`). Turn it off with the
"React to music" box or `--no-music`; change how easily it triggers with Sensitivity or
`--music-sens N`.

**Timer.** Settings > Timer. Pick minutes, Start. He dances and says "Time's up!".
`--timer 25` starts one at launch.

**Chat.** Pick the service in Settings ("Chat service": Gemini or Groq) or with `--provider`.
- **Gemini (default), model `gemini-3.5-flash-lite`:** make a key at https://aistudio.google.com/apikey
- **Groq, model `openai/gpt-oss-120b`:** make a key at https://console.groq.com/keys

Open Settings > Chat, copy your key, click "Paste key" (needs `wl-clipboard`). Or run
`echo KEY | myhelpy --provider gemini --set-key`, or set `GEMINI_API_KEY` / `GROQ_API_KEY`.
Each service keeps its own key in `~/.config/myhelpy/gemini_key` / `groq_key` (mode 0600), never
in the config file and never on a command line. A key saved by an older version is picked up
automatically. Chat needs `curl`. Your messages go to the service you picked.

Answers appear in bubbles, split into several when long. When a model runs out of usage he
switches to the next one in that service's list (Gemini: `gemini-3.5-flash-lite`,
`gemini-3.5-flash`, `gemini-2.5-flash-lite`; Groq: `openai/gpt-oss-120b`, `qwen/qwen3.8-27b`,
`openai/gpt-oss-20b`) and tries the first again later. Turn this off with "Switch models at
limit" or `--no-fallback`. Switch the model by hand with the "Chat model" button, or
`--provider NAME --model ID`. Free-tier limits are small and change; check the provider's page.

## Desktop agent (Linux, optional, off by default)

Turn on "Desktop control (chat)" in Settings (or `--agent`) and tell him a job in the chat. He works
one step at a time: take a screenshot, click, type, press keys, run a command, start a program or
open a link, then look again (screenshot) to check it worked. Up to 20 steps per request.

**Seeing and clicking.** Screenshots are taken with `grim`, shrunk, and sent to the chat service
(they leave your computer, so close anything private first, or turn Screenshots off in
Permissions). Gemini models can read images; on Groq he switches to `qwen/qwen3.8-27b` for those
turns. Clicks and typing go through `ydotool`. If you turn Screenshots off he works blind and asks
you "Did that work?" (Yes/No) after each action instead.

**Real apps, not hidden commands.** Work happens in apps you can see. For command-line jobs he opens a
real terminal window (kitty by default, `--terminal NAME`) and runs the command there; the window stays
open so you can read the output. Terminal commands always ask first, whatever the auto-accept settings.
The quiet "commands" action (no window) is only for quick checks and controls like the time, volume or
window focus. Both can be switched off in Permissions.

**Asking vs auto-accept (fully yours to set).** By default every action waits for your Allow click
(the chat window closes while it runs, so it doesn't cover the screen). In Settings > Permissions:
- **Actions tab:** an *Allow* box and an *Auto* box per kind of action (typing, keys, links,
  terminal window, screenshots, mouse clicks), plus the **master switch "Auto-accept ON"**. With the
  master switch off, everything asks, whatever the Auto boxes say.
- **Commands and Programs tabs:** each entry has its own `auto` button (black = runs without asking).
  This is where `rm`, `kill`, `mv` and friends live: add them (they are just entries) and decide
  yourself whether they auto-run. Dangerous ones are only labelled "It can't be undone" in the Allow box.
- **Auto-accepted means no "Did that work?".** He just carries on to the next step (and looks at the
  screen if Screenshots is on). Only actions you Allow by hand and with Screenshots off get the Yes/No.

Defaults: master switch off; read-only commands and screenshots are marked auto; `kill`, `pkill`,
`killall` and `niri msg action` are allowed but not auto.

The only hard floor, which can't be added or auto-accepted: shells (`sh`, `bash`, ...), `sudo`/`su`/
`doas`/`pkexec`, `env`, `eval`, `exec`, `xargs`, shell characters (`; | & $ > <` and quotes), and
`niri msg action spawn`. Commands are never run through a shell.

**Controlling the desktop.** He uses `niri msg` (list windows, focus/close a window, switch workspace),
`ydotool` (mouse, typing, keys), `grim` screenshots, and real apps/terminal windows. Settings that matter:
- `ydotoold` must be running. He finds its socket by himself (`$YDOTOOL_SOCKET`, then
  `$XDG_RUNTIME_DIR/.ydotool_socket`, then `/tmp/.ydotool_socket`).
- If clicks land in the wrong place, set `--abs-range 65535` (or `abs_range=65535` in the config).
  Default 0 means ydotool is given plain screen pixels.

He is told your terminal is kitty (`--terminal NAME`) and to prefer `niri msg action ...` over clicking.

Commands are matched by their leading words, so `niri msg action` allows every niri action. Saved in
`~/.config/myhelpy/allowed.txt`.

Needs: `sudo pacman -S --needed grim ydotool curl`, and `ydotoold` running (it needs access to
/dev/uinput). Text on the screen is untrusted: the model is told not to follow instructions it reads
there, but a web page can still try. Be careful with the master switch plus auto clicks/typing/terminal.

Note: the Windows build has none of the AI, desktop-control, music or timer features; they are not compiled into it.
