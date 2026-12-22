//! What the desktop-control chat is allowed to do, and what it may do without asking.
//! Stored in ~/.config/myhelpy/allowed.txt and edited from Settings > Permissions.

use std::path::PathBuf;

/// Names that can never be put on a list: shells and root helpers, so that text the model reads
/// somewhere can't turn into an arbitrary shell or a root command. Everything else is up to you.
pub const NEVER: &[&str] = &[
    "sh", "bash", "zsh", "fish", "dash", "ksh", "csh", "tcsh", "sudo", "su", "doas", "pkexec", "env", "eval",
    "exec", "xargs",
];

/// Commands that get a "can't be undone" warning in the Allow box. They are not special otherwise:
/// you decide on the Permissions screen whether any of them may run without asking.
pub const DANGEROUS: &[&str] = &[
    "kill", "pkill", "killall", "rm", "mv", "cp", "dd", "mkfs", "chmod", "chown", "systemctl", "reboot", "poweroff",
    "shutdown", "loginctl",
];

const DEFAULT_CMDS: &[&str] = &[
    "date", "uptime", "df", "free", "uname", "whoami", "hostname", "pwd", "ls", "playerctl", "wpctl",
    "brightnessctl", "notify-send", "niri msg windows", "niri msg focused-window", "niri msg workspaces",
    "niri msg outputs", "niri msg --json windows", "niri msg --json focused-window", "niri msg --json workspaces",
    "niri msg action", "kill", "pkill", "killall",
];
/// Commands that start out allowed to run without asking (once auto-accept is switched on).
const DEFAULT_AUTO_CMDS: &[&str] = &[
    "date", "uptime", "df", "free", "uname", "whoami", "hostname", "pwd", "ls", "playerctl", "wpctl",
    "brightnessctl", "notify-send", "niri msg windows", "niri msg focused-window", "niri msg workspaces",
    "niri msg outputs", "niri msg --json windows", "niri msg --json focused-window", "niri msg --json workspaces",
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
    /// entries of `cmds` that may run without asking
    pub auto_cmds: Vec<String>,
    /// entries of `apps` that may start without asking
    pub auto_apps: Vec<String>,

    // what he may do at all
    pub typing: bool,
    pub keys: bool,
    pub links: bool,
    pub programs: bool,
    pub commands: bool,
    pub terminal: bool,
    pub screen: bool,
    pub mouse: bool,

    /// master switch: when off, everything asks. When on, the "auto" switches below apply.
    pub auto: bool,
    pub auto_typing: bool,
    pub auto_keys: bool,
    pub auto_links: bool,
    pub auto_terminal: bool,
    pub auto_screen: bool,
    pub auto_mouse: bool,
}

pub fn path() -> PathBuf {
    crate::config::dir().join("allowed.txt")
}

/// Characters that never appear in a command or program name we accept.
fn bad_char(c: char) -> bool {
    c.is_control() || "\"'`\\;|&$<>(){}*?~!#".contains(c)
}

fn strings(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}

impl Perms {
    pub fn defaults() -> Perms {
        Perms {
            cmds: strings(DEFAULT_CMDS),
            apps: strings(DEFAULT_APPS),
            auto_cmds: strings(DEFAULT_AUTO_CMDS),
            auto_apps: strings(DEFAULT_APPS),
            typing: true,
            keys: true,
            links: true,
            programs: true,
            commands: true,
            terminal: true,
            screen: true,
            mouse: true,
            auto: false,
            auto_typing: false,
            auto_keys: false,
            auto_links: false,
            auto_terminal: false,
            auto_screen: true,
            auto_mouse: false,
        }
    }

    pub fn load() -> Perms {
        let Ok(text) = std::fs::read_to_string(path()) else { return Perms::defaults() };
        let mut p = Perms { cmds: vec![], apps: vec![], auto_cmds: vec![], auto_apps: vec![], ..Perms::defaults() };
        for line in text.lines() {
            let (k, v) = line.split_once(' ').unwrap_or((line, ""));
            let v = v.trim();
            let on = v == "on";
            match k {
                "cmd" if clean_cmd(v).is_ok() => p.cmds.push(v.to_string()),
                "app" if clean_app(v).is_ok() => p.apps.push(v.to_string()),
                "autocmd" => p.auto_cmds.push(v.to_string()),
                "autoapp" => p.auto_apps.push(v.to_string()),
                "typing" => p.typing = on,
                "keys" => p.keys = on,
                "links" => p.links = on,
                "programs" => p.programs = on,
                "commands" => p.commands = on,
                "terminal" => p.terminal = on,
                "screen" => p.screen = on,
                "mouse" => p.mouse = on,
                "auto" => p.auto = on,
                "auto_typing" => p.auto_typing = on,
                "auto_keys" => p.auto_keys = on,
                "auto_links" => p.auto_links = on,
                "auto_terminal" => p.auto_terminal = on,
                "auto_screen" => p.auto_screen = on,
                "auto_mouse" => p.auto_mouse = on,
                _ => {}
            }
        }
        let (cmds, apps) = (p.cmds.clone(), p.apps.clone());
        p.auto_cmds.retain(|c| cmds.contains(c));
        p.auto_apps.retain(|a| apps.contains(a));
        p
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(crate::config::dir());
        let on = |b: bool| if b { "on" } else { "off" };
        let mut s = String::new();
        for (k, v) in [
            ("typing", self.typing),
            ("keys", self.keys),
            ("links", self.links),
            ("programs", self.programs),
            ("commands", self.commands),
            ("terminal", self.terminal),
            ("screen", self.screen),
            ("mouse", self.mouse),
            ("auto", self.auto),
            ("auto_typing", self.auto_typing),
            ("auto_keys", self.auto_keys),
            ("auto_links", self.auto_links),
            ("auto_terminal", self.auto_terminal),
            ("auto_screen", self.auto_screen),
            ("auto_mouse", self.auto_mouse),
        ] {
            s.push_str(&format!("{k} {}\n", on(v)));
        }
        for c in &self.cmds {
            s.push_str(&format!("cmd {c}\n"));
        }
        for c in &self.auto_cmds {
            s.push_str(&format!("autocmd {c}\n"));
        }
        for a in &self.apps {
            s.push_str(&format!("app {a}\n"));
        }
        for a in &self.auto_apps {
            s.push_str(&format!("autoapp {a}\n"));
        }
        let _ = std::fs::write(path(), s);
    }

    /// The most specific allowed entry that covers this command (already split into words).
    pub fn cmd_entry(&self, args: &[String]) -> Option<&String> {
        self.cmds
            .iter()
            .filter(|entry| {
                let words: Vec<&str> = entry.split_whitespace().collect();
                !words.is_empty() && args.len() >= words.len() && words.iter().zip(args).all(|(w, a)| *w == a)
            })
            .max_by_key(|e| e.split_whitespace().count())
    }

    pub fn cmd_allowed(&self, args: &[String]) -> bool {
        self.cmd_entry(args).is_some()
    }

    /// May this command run without asking? (Needs the master switch and its entry marked auto.)
    pub fn cmd_auto(&self, args: &[String]) -> bool {
        self.auto && self.cmd_entry(args).is_some_and(|e| self.auto_cmds.contains(e))
    }

    pub fn app_allowed(&self, name: &str) -> bool {
        self.apps.iter().any(|a| a == name)
    }

    pub fn app_auto(&self, name: &str) -> bool {
        self.auto && self.auto_apps.iter().any(|a| a == name)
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

    pub fn remove_cmd(&mut self, i: usize) {
        if i < self.cmds.len() {
            let c = self.cmds.remove(i);
            self.auto_cmds.retain(|a| *a != c);
        }
    }

    pub fn remove_app(&mut self, i: usize) {
        if i < self.apps.len() {
            let a = self.apps.remove(i);
            self.auto_apps.retain(|x| *x != a);
        }
    }

    pub fn toggle_auto_cmd(&mut self, i: usize) {
        if let Some(c) = self.cmds.get(i).cloned() {
            toggle(&mut self.auto_cmds, c);
        }
    }

    pub fn toggle_auto_app(&mut self, i: usize) {
        if let Some(a) = self.apps.get(i).cloned() {
            toggle(&mut self.auto_apps, a);
        }
    }
}

fn toggle(list: &mut Vec<String>, item: String) {
    if let Some(i) = list.iter().position(|x| *x == item) {
        list.remove(i);
    } else {
        list.push(item);
    }
}

fn clean_cmd(text: &str) -> Result<String, String> {
    let c = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if c.is_empty() || c.len() > 60 || c.chars().any(bad_char) {
        return Err("Use plain words only, no quotes or symbols like ; | & $ < >.".into());
    }
    let first = c.split(' ').next().unwrap_or("");
    if NEVER.contains(&first) {
        return Err(format!("\"{first}\" is never allowed (it is a shell or a root helper)."));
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
        return Err(format!("\"{a}\" is never allowed (it is a shell or a root helper)."));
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
        assert!(p.cmd_allowed(&w("niri msg --json windows")));
        assert!(!p.cmd_allowed(&w("niri msg quit")));
        assert!(!p.cmd_allowed(&w("niri")));
        assert!(!p.cmd_allowed(&w("datex")));
    }

    #[test]
    fn auto_follows_the_entry_and_the_master_switch() {
        let mut p = Perms::defaults();
        assert!(!p.cmd_auto(&w("date")), "master switch is off");
        p.auto = true;
        assert!(p.cmd_auto(&w("date")));
        assert!(!p.cmd_auto(&w("kill 5")), "kill is allowed but not auto by default");
        assert!(!p.cmd_auto(&w("niri msg action close-window")));
        // the user decides: make kill and a niri action auto
        let i = p.cmds.iter().position(|c| c == "kill").unwrap();
        p.toggle_auto_cmd(i);
        assert!(p.cmd_auto(&w("kill 5")));
        p.toggle_auto_cmd(i);
        assert!(!p.cmd_auto(&w("kill 5")));
        // a more specific entry wins over a general one
        p.add_cmd("niri msg action focus-workspace").unwrap();
        let j = p.cmds.len() - 1;
        p.toggle_auto_cmd(j);
        assert!(p.cmd_auto(&w("niri msg action focus-workspace 2")));
        assert!(!p.cmd_auto(&w("niri msg action close-window")));
        // removing an entry removes its auto flag too
        p.remove_cmd(j);
        assert!(!p.auto_cmds.contains(&"niri msg action focus-workspace".to_string()));
        // programs
        assert!(p.app_auto("kitty"));
        let k = p.apps.iter().position(|a| a == "kitty").unwrap();
        p.toggle_auto_app(k);
        assert!(!p.app_auto("kitty") && p.app_allowed("kitty"));
    }

    #[test]
    fn rm_can_be_allowed_and_even_auto_if_the_user_says_so() {
        let mut p = Perms::defaults();
        p.auto = true;
        assert!(!p.cmd_allowed(&w("rm x")));
        p.add_cmd("rm").unwrap();
        assert!(p.cmd_allowed(&w("rm x")) && !p.cmd_auto(&w("rm x")));
        let i = p.cmds.len() - 1;
        p.toggle_auto_cmd(i);
        assert!(p.cmd_auto(&w("rm x")));
    }

    #[test]
    fn adding_is_checked() {
        let mut p = Perms::defaults();
        assert!(p.add_cmd("ip addr").is_ok());
        assert!(p.cmd_allowed(&w("ip addr show")));
        assert!(p.add_cmd("ip addr").is_err()); // duplicate
        for bad in ["bash", "date; id", "sudo ls", "niri msg action spawn -- kitty", "", "a|b"] {
            assert!(p.add_cmd(bad).is_err(), "{bad}");
        }
        assert!(p.add_app("btop").is_ok() && p.app_allowed("btop"));
        for bad in ["bash", "/usr/bin/foo", "a b", ".x", ""] {
            assert!(p.add_app(bad).is_err(), "{bad}");
        }
    }
}
