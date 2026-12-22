# MyHelpy (Linux)

Linux version of MyHelpy. Source only, no CI builds in this repo. The Windows exe release lives in the `myhelpy` repository.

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

**Asking vs auto-accept.** By default every action waits for your Allow click (the chat window
closes while it runs, so it doesn't cover the screen). In Settings > Permissions > Actions:
- *Auto-accept simple actions* runs these without asking: screenshots, read-only commands (date,
  uptime, ls, ...), volume/media/brightness, `niri msg action focus-*`, arrow/page/tab keys,
  `super+1..9`, and starting a program from your list.
- *Auto-accept clicks and typing* adds those too (riskier: a click can do anything).
- **Always asks, even with auto-accept:** `kill`, `pkill`, `killall`, `rm`, `mv`, `cp`, `chmod`,
  `chown`, `systemctl`, power commands, closing windows, quitting niri, links, Enter, Delete,
  other key combos. The Allow box says "It can't be undone" for the dangerous commands.

`kill`, `pkill` and `killall` are on the default command list; `rm` and the other risky ones can be
added in Permissions > Commands but still ask every time.

He is told your terminal is kitty (`--terminal NAME`) and to prefer `niri msg action ...` over
clicking. `niri msg action spawn` is never allowed; programs start from the Programs list.

**Settings > Permissions** edits the lists of allowed commands (an entry allows any command that
starts with those words, so `niri msg action` allows every niri action) and programs, plus switches
for typing, keys, links, programs, commands, screenshots, clicks and the two auto-accept options.
Shells, interpreters, `sudo`, `curl`, `cat` and similar can't be added. Saved in
`~/.config/myhelpy/allowed.txt`.

Needs: `sudo pacman -S --needed grim ydotool curl`, and `ydotoold` running (it needs access to
/dev/uinput). Text on the screen is untrusted: the model is told not to follow instructions it reads
there, but a web page can still try. Keep auto-accept for clicks and typing off unless you trust
what's on screen. Clicking uses ydotool's absolute mouse move, which assumes one monitor and may
be off on some setups; try it on something harmless first.

Note: the Windows code in this folder was not updated for any of these features.
