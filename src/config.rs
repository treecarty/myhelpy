//! Settings stored in ~/.config/myhelpy/config (plain key=value) and the
//! bubble messages in ~/.config/myhelpy/messages.txt (one per line).

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Provider {
    Gemini,
    Groq,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Provider::Gemini => "gemini",
            Provider::Groq => "groq",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Provider::Gemini => "Gemini",
            Provider::Groq => "Groq",
        }
    }
    pub fn from_id(s: &str) -> Option<Provider> {
        match s.trim().to_lowercase().as_str() {
            "gemini" | "google" => Some(Provider::Gemini),
            "groq" => Some(Provider::Groq),
            _ => None,
        }
    }
    pub fn other(self) -> Provider {
        match self {
            Provider::Gemini => Provider::Groq,
            Provider::Groq => Provider::Gemini,
        }
    }
    pub fn url(self) -> &'static str {
        match self {
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
            Provider::Groq => "https://api.groq.com/openai/v1/chat/completions",
        }
    }
    /// Where to make a free key.
    pub fn keys_page(self) -> &'static str {
        match self {
            Provider::Gemini => "aistudio.google.com/apikey",
            Provider::Groq => "console.groq.com/keys",
        }
    }
    pub fn models_page(self) -> &'static str {
        match self {
            Provider::Gemini => "ai.google.dev/gemini-api/docs/models",
            Provider::Groq => "console.groq.com/docs/models",
        }
    }
    fn key_file(self) -> &'static str {
        match self {
            Provider::Gemini => "gemini_key",
            Provider::Groq => "groq_key",
        }
    }
    fn env_vars(self) -> &'static [&'static str] {
        match self {
            Provider::Gemini => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
            Provider::Groq => &["GROQ_API_KEY"],
        }
    }
    /// Can this model take an image as input?
    pub fn sees_images(self, model: &str) -> bool {
        match self {
            Provider::Gemini => model.starts_with("gemini-"),
            Provider::Groq => model == "qwen/qwen3.8-27b",
        }
    }
    /// The model to use for screenshots when the chosen one can't see images.
    pub fn vision_default(self) -> &'static str {
        match self {
            Provider::Gemini => "gemini-3.5-flash-lite",
            Provider::Groq => "qwen/qwen3.8-27b",
        }
    }
    /// Models to use, best first. When one runs out of usage the next one is tried.
    pub fn chain(self) -> &'static [&'static str] {
        match self {
            Provider::Gemini => &["gemini-3.5-flash-lite", "gemini-3.5-flash", "gemini-2.5-flash-lite"],
            Provider::Groq => &["openai/gpt-oss-120b", "qwen/qwen3.8-27b", "openai/gpt-oss-20b"],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub scale: f32,
    pub float: bool,
    pub walk: bool,
    /// walk speed in percent (100 = normal)
    pub speed: u32,
    /// sprite opacity in percent
    pub opacity: u32,
    /// dance to whatever is playing (Linux)
    pub music: bool,
    /// music sensitivity in percent (100 = normal)
    pub music_sens: u32,
    /// which service answers the chat
    pub provider: Provider,
    /// Groq chat model id
    pub model: String,
    /// Gemini chat model id
    pub gemini_model: String,
    /// let the chat use the desktop (look, click, type), each action confirmed
    pub agent: bool,
    /// switch to another free model when one runs out of usage
    pub fallback: bool,
    /// terminal the model is told to use for desktop control
    pub terminal: String,
    /// ydotool's absolute mouse range; 0 = screen pixels (try 65535 if clicks land in the wrong place)
    pub abs_range: u32,
    /// start a timer (minutes) at launch; not saved
    pub timer: Option<u32>,
    pub talk_click: bool,
    pub drag: bool,
    pub bubbles: bool,
    pub bubble_secs: u32,
    pub water: bool,
    pub water_mins: u32,
    pub bottom: i32,
    pub overlay: bool,
    pub output: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            scale: 0.4,
            float: false,
            walk: true,
            speed: 100,
            opacity: 100,
            music: true,
            music_sens: 100,
            provider: Provider::Gemini,
            model: DEFAULT_MODEL.to_string(),
            gemini_model: DEFAULT_GEMINI_MODEL.to_string(),
            agent: false,
            fallback: true,
            terminal: "kitty".to_string(),
            abs_range: 0,
            timer: None,
            talk_click: true,
            drag: true,
            bubbles: true,
            bubble_secs: 60,
            water: true,
            water_mins: 45,
            bottom: 0,
            overlay: false,
            output: None,
        }
    }
}

pub const BUBBLE_STEPS: &[u32] = &[10, 20, 30, 45, 60, 90, 120, 180, 300, 600, 900, 1800, 3600];
pub const WATER_STEPS: &[u32] = &[1, 5, 10, 15, 20, 30, 45, 60, 90, 120];
/// Groq's free models change; llama-3.1-8b-instant was shut down on 2026-08-16.
pub const DEFAULT_MODEL: &str = "openai/gpt-oss-120b";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.5-flash-lite";
pub const SENS_STEPS: &[u32] = &[25, 50, 100, 150, 200, 300];
pub const TIMER_STEPS: &[u32] = &[1, 2, 5, 10, 15, 20, 25, 30, 45, 60, 90, 120];
pub const SPEED_STEPS: &[u32] = &[50, 100, 150, 200, 300];
pub const OPACITY_STEPS: &[u32] = &[20, 30, 40, 50, 60, 70, 80, 90, 100];

/// Next value in a ladder of allowed values (up or down).
pub fn step(steps: &[u32], cur: u32, up: bool) -> u32 {
    if up {
        steps.iter().copied().find(|&s| s > cur).unwrap_or(*steps.last().unwrap())
    } else {
        steps.iter().copied().rev().find(|&s| s < cur).unwrap_or(steps[0])
    }
}

pub fn dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("myhelpy")
}

/// Carry settings, messages and the Groq key over from an older version's folder, once.
/// Files that already exist in the new folder are never overwritten.
pub fn migrate_old() {
    let new = dir();
    let marker = new.join(".migrated");
    if marker.exists() {
        return;
    }
    let mut olds = vec![new.with_file_name("helpy-pet")];
    // an older MyHelpy that kept its files next to the binary's name in another case
    olds.push(new.with_file_name("MyHelpy"));
    for old in olds.into_iter().filter(|o| o.is_dir() && *o != new) {
        let _ = std::fs::create_dir_all(&new);
        for f in ["config", "messages.txt", "groq_key", "gemini_key"] {
            let (from, to) = (old.join(f), new.join(f));
            if from.is_file() && !to.exists() && std::fs::copy(&from, &to).is_ok() && f.ends_with("_key") {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
    }
    if new.is_dir() {
        let _ = std::fs::write(marker, "");
    }
}
pub fn config_path() -> PathBuf {
    dir().join("config")
}
pub fn messages_path() -> PathBuf {
    dir().join("messages.txt")
}

const DEFAULT_MESSAGES: &str = "\
Hi there!
Don't forget to stretch!
You're doing great.
I'm just hanging out down here.
Remember to blink!
Take a deep breath.
Want to hear a joke? Me neither.
Click me, I dare you!
";

impl Config {
    pub fn load() -> Config {
        let (mut c, provider_saved) = Self::parse_file();
        // first run with this setting: use whichever service already has a key
        if !provider_saved && load_key(Provider::Gemini).is_none() && load_key(Provider::Groq).is_some() {
            c.provider = Provider::Groq;
        }
        c
    }

    /// Model id for the current service.
    pub fn model(&self) -> &str {
        match self.provider {
            Provider::Gemini => &self.gemini_model,
            Provider::Groq => &self.model,
        }
    }

    pub fn set_model(&mut self, m: String) {
        match self.provider {
            Provider::Gemini => self.gemini_model = m,
            Provider::Groq => self.model = m,
        }
    }

    fn parse_file() -> (Config, bool) {
        let mut c = Config::default();
        let mut provider_saved = false;
        let Ok(text) = std::fs::read_to_string(config_path()) else { return (c, false) };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let b = || v == "true";
            match k {
                "scale" => c.scale = v.parse().unwrap_or(c.scale),
                "float" => c.float = b(),
                "walk" => c.walk = b(),
                "speed" => c.speed = v.parse().unwrap_or(c.speed).clamp(10, 500),
                "opacity" => c.opacity = v.parse().unwrap_or(c.opacity).clamp(10, 100),
                "music" => c.music = b(),
                "music_sens" => c.music_sens = v.parse().unwrap_or(c.music_sens).clamp(10, 1000),
                "provider" => {
                    if let Some(p) = Provider::from_id(v) {
                        c.provider = p;
                        provider_saved = true;
                    }
                }
                "model" if !v.is_empty() => c.model = v.to_string(),
                "gemini_model" if !v.is_empty() => c.gemini_model = v.to_string(),
                "agent" => c.agent = b(),
                "fallback" => c.fallback = b(),
                "terminal" if !v.is_empty() => c.terminal = v.to_string(),
                "abs_range" => c.abs_range = v.parse().unwrap_or(0),
                "talk_click" => c.talk_click = b(),
                "drag" => c.drag = b(),
                "bubbles" => c.bubbles = b(),
                "bubble_secs" => c.bubble_secs = v.parse().unwrap_or(c.bubble_secs).max(1),
                "water" => c.water = b(),
                "water_mins" => c.water_mins = v.parse().unwrap_or(c.water_mins).max(1),
                "bottom" => c.bottom = v.parse().unwrap_or(0),
                "overlay" => c.overlay = b(),
                "output" if !v.is_empty() => c.output = Some(v.to_string()),
                _ => {}
            }
        }
        c.scale = c.scale.clamp(0.1, 4.0);
        (c, provider_saved)
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        let text = format!(
            "scale={}\nfloat={}\nwalk={}\nspeed={}\nopacity={}\nmusic={}\nmusic_sens={}\nprovider={}\nmodel={}\ngemini_model={}\nagent={}\nfallback={}\nterminal={}\nabs_range={}\ntalk_click={}\ndrag={}\nbubbles={}\nbubble_secs={}\nwater={}\nwater_mins={}\nbottom={}\noverlay={}\noutput={}\n",
            self.scale,
            self.float,
            self.walk,
            self.speed,
            self.opacity,
            self.music,
            self.music_sens,
            self.provider.id(),
            self.model,
            self.gemini_model,
            self.agent,
            self.fallback,
            self.terminal,
            self.abs_range,
            self.talk_click,
            self.drag,
            self.bubbles,
            self.bubble_secs,
            self.water,
            self.water_mins,
            self.bottom,
            self.overlay,
            self.output.clone().unwrap_or_default()
        );
        let _ = std::fs::write(config_path(), text);
    }
}

/// Make sure the messages file exists (so "Edit messages" has something to open).
pub fn ensure_messages_file() {
    let p = messages_path();
    if !p.exists() {
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::write(p, DEFAULT_MESSAGES);
    }
}

// ---- API keys: an environment variable, or a private file in the config folder

pub fn key_path(p: Provider) -> PathBuf {
    dir().join(p.key_file())
}

pub fn load_key(p: Provider) -> Option<String> {
    let from_env = p
        .env_vars()
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(|k| k.trim().to_string())
        .find(|k| !k.is_empty());
    from_env.or_else(|| {
        std::fs::read_to_string(key_path(p)).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    })
}

/// True when the key comes from the environment, so "forget" can't remove it.
pub fn key_from_env(p: Provider) -> bool {
    p.env_vars().iter().any(|v| std::env::var(v).is_ok_and(|k| !k.trim().is_empty()))
}

/// A key is one token without spaces or quotes (we put it into a curl config file).
pub fn valid_key(k: &str) -> bool {
    k.len() >= 10 && k.len() <= 300 && k.chars().all(|c| c.is_ascii_graphic() && c != '"' && c != '\\')
}

pub fn save_key(p: Provider, k: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir())?;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600); // only you can read it
    }
    o.open(key_path(p))?.write_all(k.as_bytes())
}

pub fn clear_key(p: Provider) {
    let _ = std::fs::remove_file(key_path(p));
}

pub fn save_messages(msgs: &[String]) {
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(messages_path(), msgs.join("\n") + "\n");
}

/// Re-read on every use so edits apply without a restart.
pub fn load_messages() -> Vec<String> {
    let text = std::fs::read_to_string(messages_path()).unwrap_or_else(|_| DEFAULT_MESSAGES.into());
    let v: Vec<String> = text
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    if v.is_empty() {
        DEFAULT_MESSAGES.lines().map(String::from).collect()
    } else {
        v
    }
}

pub const WATER_MESSAGES: &[&str] = &["Go drink water, it's healthy!"];

#[cfg(test)]
mod migrate_tests {
    use super::*;

    #[test]
    fn old_folder_key_is_carried_over_once() {
        let base = std::env::temp_dir().join(format!("myhelpy-mig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("helpy-pet")).unwrap();
        std::fs::write(base.join("helpy-pet/groq_key"), "gsk_old_key_123456\n").unwrap();
        std::fs::write(base.join("helpy-pet/config"), "scale=0.7\n").unwrap();
        std::fs::create_dir_all(base.join("myhelpy")).unwrap();
        std::fs::write(base.join("myhelpy/config"), "scale=0.3\n").unwrap(); // must stay
        std::env::set_var("XDG_CONFIG_HOME", &base);
        migrate_old();
        assert_eq!(std::fs::read_to_string(base.join("myhelpy/groq_key")).unwrap().trim(), "gsk_old_key_123456");
        assert_eq!(std::fs::read_to_string(base.join("myhelpy/config")).unwrap(), "scale=0.3\n");
        // forgetting the key must not bring it back on the next start
        std::fs::remove_file(base.join("myhelpy/groq_key")).unwrap();
        migrate_old();
        assert!(!base.join("myhelpy/groq_key").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
