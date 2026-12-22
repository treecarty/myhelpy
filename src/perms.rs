//! What the desktop-control chat is allowed to do. Stored in ~/.config/myhelpy/allowed.txt
//! and edited from Settings > Permissions.

use std::path::PathBuf;

/// Names that can never be put on a list, because they run arbitrary code or send data out.
pub const NEVER: &[&str] = &[
    "sh", "bash", "zsh", "fish", "dash", "ksh", "csh", "tcsh", "python", "python3", "perl", "ruby", "node", "lua",
    "php", "env", "sudo", "su", "doas", "pkexec", "dd", "mkfs", "curl", "wget", "nc", "ncat", "ssh", "scp", "xargs",
    "eval", "exec", "tee", "cat", "less", "more", "head", "tail", "grep", "find", "awk", "sed", "xdg-open",
];

/// Commands that can be allowed but are never auto-accepted: they always ask, every time.
pub const DANGEROUS: &[&str] = &[
    "kill", "pkill", "killall", "rm", "mv", "cp", "chmod", "chown", "systemctl", "reboot", "poweroff", "shutdown",
    "loginctl",
];

const DEFAULT_CMDS: &[&str] = &[
    "date", "uptime", "df", "free", "uname", "whoami", "hostname", "pwd", "ls", "playerctl", "wpctl",
    "brightnessctl", "notify-send", "niri msg windows", "niri msg focused-window", "niri msg workspaces",
    "niri msg outputs", "niri msg action", "kill", "pkill", "killall",
];
const DEFAULT_APPS: &[&str] = &[
    "kitty", "firefox", "chromium", "nautilus", "thunar", "dolphin", "code", "spotify", "discord", "mpv", "vlc",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Perms {
    /// allowed commands: each entry is the start of a command (`niri msg action` allows any action)
    pub cmds: Vec<String>,
    /// programs he may start by name
    pub apps: Vec<String>,
    pub typing: bool,
    pub keys: bool,
    pub links: bool,
    pub programs: bool,
    pub commands: bool,
    /// screenshots, so he can see the screen
    pub screen: bool,
    /// mouse clicks
    pub mouse: bool,
    /// run a command in a visible terminal window
    pub terminal: bool,
    /// run simple, harmless actions without asking
    pub auto: bool,
    /// also run clicks and typing without asking (riskier)
    pub auto_input: bool,
}

pub fn path() -> PathBuf {
    crate::config::dir().join("allowed.txt")
}

/// Characters that never appear in a command or program name we accept.
fn bad_char(c: char) -> bool {
    c.is_control() || "\"'`\\;|&$<>(){}*?~!#".contains(c)
}

impl Perms {
    pub fn defaults() -> Perms {
        Perms {
            cmds: DEFAULT_CMDS.iter().map(|s| s.to_string()).collect(),
            apps: DEFAULT_APPS.iter().map(|s| s.to_string()).collect(),
            typing: true,
            keys: true,
            links: true,
            programs: true,
            commands: true,
            screen: true,
            mouse: true,
            terminal: true,
            auto: false,
            auto_input: false,
        }
    }

    pub fn load() -> Perms {
        let Ok(text) = std::fs::read_to_string(path()) else { return Perms::defaults() };
        let mut p = Perms { cmds: vec![], apps: vec![], ..Perms::defaults() };
        for line in text.lines() {
            let (k, v) = line.split_once(' ').unwrap_or((line, ""));
            let v = v.trim();
            match k {
                "cmd" if clean_cmd(v).is_ok() => p.cmds.push(v.to_string()),
                "app" if clean_app(v).is_ok() => p.apps.push(v.to_string()),
                "typing" => p.typing = v == "on",
                "keys" => p.keys = v == "on",
                "links" => p.links = v == "on",
                "programs" => p.programs = v == "on",
                "commands" => p.commands = v == "on",
                "screen" => p.screen = v == "on",
                "mouse" => p.mouse = v == "on",
                "terminal" => p.terminal = v == "on",
                "auto" => p.auto = v == "on",
                "auto_input" => p.auto_input = v == "on",
                _ => {}
            }
        }
        p
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(crate::config::dir());
        let on = |b: bool| if b { "on" } else { "off" };
        let mut s = format!(
            "typing {}\nkeys {}\nlinks {}\nprograms {}\ncommands {}\nscreen {}\nmouse {}\nterminal {}\nauto {}\nauto_input {}\n",
            on(self.typing),
            on(self.keys),
            on(self.links),
            on(self.programs),
            on(self.commands),
            on(self.screen),
            on(self.mouse),
            on(self.terminal),
            on(self.auto),
            on(self.auto_input)
        );
        for c in &self.cmds {
            s.push_str(&format!("cmd {c}\n"));
        }
        for a in &self.apps {
            s.push_str(&format!("app {a}\n"));
        }
        let _ = std::fs::write(path(), s);
    }

    /// Does the allowed list cover this command (already split into words)?
    pub fn cmd_allowed(&self, args: &[String]) -> bool {
        self.cmds.iter().any(|entry| {
            let words: Vec<&str> = entry.split_whitespace().collect();
            !words.is_empty() && args.len() >= words.len() && words.iter().zip(args).all(|(w, a)| *w == a)
        })
    }

    pub fn app_allowed(&self, name: &str) -> bool {
        self.apps.iter().any(|a| a == name)
    }

    pub fn add_cmd(&mut self, text: &str) -> Result<(), String> {
        let c = clean_cmd(text)?;
        if self.cmds.contains(&c) {
            return Err("That one is already on the list.".into());
        }
        self.cmds.push(c);
        Ok(())
    }

    pub fn add_app(&mut self, text: &str) -> Result<(), String> {
        let a = clean_app(text)?;
        if self.apps.contains(&a) {
            return Err("That one is already on the list.".into());
        }
        self.apps.push(a);
        Ok(())
    }
}

fn clean_cmd(text: &str) -> Result<String, String> {
    let c = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if c.is_empty() || c.len() > 60 || c.chars().any(bad_char) {
        return Err("Use plain words only, no quotes or symbols like ; | & $ < >.".into());
    }
    let first = c.split(' ').next().unwrap_or("");
    if NEVER.contains(&first) {
        return Err(format!("\"{first}\" is never allowed (it can run anything or delete things)."));
    }
    if first == "niri" && c.split(' ').any(|w| w == "spawn" || w == "spawn-sh") {
        return Err("niri spawn is never allowed. Put the program on the Programs list instead.".into());
    }
    Ok(c)
}

fn clean_app(text: &str) -> Result<String, String> {
    let a = text.trim();
    let ok = !a.is_empty()
        && a.len() <= 40
        && a.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && !a.starts_with('.');
    if !ok {
        return Err("A program name is letters, digits, . _ - only (no paths).".into());
    }
    if NEVER.contains(&a) {
        return Err(format!("\"{a}\" is never allowed (it can run anything or delete things)."));
    }
    Ok(a.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn commands_match_by_leading_words() {
        let p = Perms::defaults();
        assert!(p.cmd_allowed(&w("date")));
        assert!(p.cmd_allowed(&w("date -u")));
        assert!(p.cmd_allowed(&w("niri msg action focus-workspace 2")));
        assert!(p.cmd_allowed(&w("niri msg windows")));
        assert!(!p.cmd_allowed(&w("niri msg quit")));
        assert!(!p.cmd_allowed(&w("niri")));
        assert!(!p.cmd_allowed(&w("datex")));
        assert!(!p.cmd_allowed(&w("ls2")));
    }

    #[test]
    fn adding_is_checked() {
        let mut p = Perms::defaults();
        assert!(p.add_cmd("ip addr").is_ok());
        assert!(p.cmd_allowed(&w("ip addr show")));
        assert!(p.add_cmd("ip addr").is_err()); // duplicate
        for bad in ["bash", "date; id", "sudo ls", "cat x", "niri msg action spawn -- kitty", "", "a|b"] {
            assert!(p.add_cmd(bad).is_err(), "{bad}");
        }
        assert!(p.add_app("btop").is_ok() && p.app_allowed("btop"));
        for bad in ["bash", "/usr/bin/foo", "a b", ".x", "xdg-open", ""] {
            assert!(p.add_app(bad).is_err(), "{bad}");
        }
    }
}
