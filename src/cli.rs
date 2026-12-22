//! Command-line flags (shared by the Linux and Windows backends).

use crate::config::{self, Config};

/// Print text. A Windows GUI program has no console, so it uses a message box there.
fn show(text: &str) {
    #[cfg(unix)]
    println!("{text}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK};
        let t: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let cap: Vec<u16> = "MyHelpy".encode_utf16().chain(Some(0)).collect();
        unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), cap.as_ptr(), MB_OK) };
    }
}

/// Stop other running copies of myhelpy.
fn quit_running() {
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("pkill").args(["-x", "myhelpy"]).status();
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let me = format!("PID ne {}", std::process::id());
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/IM", "myhelpy.exe", "/FI", &me])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    }
}

pub fn parse_args() -> Config {
    config::migrate_old();
    let mut c = Config::load();
    let mut args = std::env::args().skip(1);
    // next argument parsed as a number (keeps the old value if missing or bad)
    fn num<T: std::str::FromStr>(args: &mut impl Iterator<Item = String>, old: T) -> T {
        args.next().and_then(|v| v.parse().ok()).unwrap_or(old)
    }
    while let Some(a) = args.next() {
        match a.as_str() {
            "--scale" => c.scale = num(&mut args, c.scale),
            "--bottom" => c.bottom = num(&mut args, c.bottom),
            "--output" => c.output = args.next(),
            "--overlay" => c.overlay = true,
            "--float" => c.float = true,
            "--no-float" => c.float = false,
            "--no-walk" => c.walk = false,
            "--speed" => c.speed = (num(&mut args, c.speed as f32 / 100.0) * 100.0) as u32,
            "--opacity" => c.opacity = num(&mut args, c.opacity),
            "--no-drag" => c.drag = false,
            "--no-talk" => c.talk_click = false,
            "--no-bubbles" => c.bubbles = false,
            "--bubble-secs" => c.bubble_secs = num(&mut args, c.bubble_secs),
            "--no-water" => c.water = false,
            "--water-mins" => c.water_mins = num(&mut args, c.water_mins),
            "--no-fallback" => c.fallback = false,
            "--agent" => c.agent = true,
            "--no-agent" => c.agent = false,
            "--abs-range" => c.abs_range = num(&mut args, 0u32),
            "--terminal" => {
                if let Some(m) = args.next() {
                    c.terminal = m;
                }
            }
            "--no-music" => c.music = false,
            "--music-sens" => c.music_sens = num(&mut args, c.music_sens),
            "--provider" => match args.next().as_deref().and_then(config::Provider::from_id) {
                Some(p) => c.provider = p,
                None => {
                    show("--provider must be gemini or groq.");
                    std::process::exit(2);
                }
            },
            "--model" => {
                if let Some(m) = args.next() {
                    c.set_model(m); // for the chosen provider (put --provider first)
                }
            }
            "--timer" => c.timer = Some(num(&mut args, 25u32).max(1)),
            "--set-key" => {
                // reads the key from stdin so it never shows up in the process list
                let mut s = String::new();
                let _ = std::io::stdin().read_line(&mut s);
                let s = s.trim();
                if config::valid_key(s) && config::save_key(c.provider, s).is_ok() {
                    show(&format!("{} API key saved.", c.provider.name()));
                } else {
                    show("That doesn't look like a valid key. Nothing saved.");
                }
                std::process::exit(0);
            }
            "--reset" => c = Config::default(),
            "--version" => {
                show(&format!("myhelpy {}", env!("CARGO_PKG_VERSION")));
                std::process::exit(0);
            }
            "--quit" => {
                quit_running();
                std::process::exit(0);
            }
            "-h" | "--help" => {
                show(
                    "myhelpy [flags]\n\n\
                     \x20 --scale N         size multiplier (default 0.4)\n\
                     \x20 --float           hover instead of standing on the floor (--no-float)\n\
                     \x20 --no-walk         stand still, no walking\n\
                     \x20 --speed N         walking speed, 1.0 = normal\n\
                     \x20 --opacity PCT     10 to 100\n\
                     \x20 --bottom PX       raise the floor by PX\n\
                     \x20 --output NAME     monitor name, e.g. DP-1\n\
                     \x20 --overlay         draw above fullscreen windows\n\
                     \x20 --no-drag         turn off mouse dragging\n\
                     \x20 --no-talk         don't talk when clicked\n\
                     \x20 --no-bubbles      turn off random chat bubbles\n\
                     \x20 --bubble-secs N   seconds between chat bubbles\n\
                     \x20 --no-water        turn off water reminders\n\
                     \x20 --water-mins N    minutes between water reminders\n\
                     \x20 --no-music        don't react to music (Linux)\n\
                     \x20 --music-sens N    music sensitivity, 100 = normal\n\
                     \x20 --timer MIN       start a timer at launch\n\
                     \x20 --provider NAME   chat service: gemini (default) or groq\n\
                     \x20 --model NAME      model for the chosen provider (put --provider first;\n\
                     \x20                    gemini-3.5-flash-lite or openai/gpt-oss-120b by default)\n\
                     \x20 --no-fallback   don't switch models when one runs out of usage\n\
                     \x20 --agent          let chat use the desktop (Linux, each action asks first)\n\
                     \x20 --terminal NAME   terminal for desktop control (default kitty)\n\
                     \x20 --abs-range N    ydotool mouse range (0 = pixels; try 65535 if clicks miss)\n\
                     \x20 --set-key         save an API key (for --provider) read from stdin\n\
                     \x20 --reset           back to the default settings\n\
                     \x20 --quit            stop a running myhelpy\n\
                     \x20 --version\n\n\
                     Left click: dance and talk   Right click: jump   Drag: pick up\n\
                     Middle click: settings\n\
                     Settings are saved in the myhelpy config folder."
                );
                std::process::exit(0);
            }
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    c.scale = c.scale.clamp(0.1, 4.0);
    c.speed = c.speed.clamp(10, 500);
    c.opacity = c.opacity.clamp(10, 100);
    c.bubble_secs = c.bubble_secs.max(1);
    c.water_mins = c.water_mins.max(1);
    c.music_sens = c.music_sens.clamp(10, 1000);
    c
}

