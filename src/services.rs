//! Things that happen in the background, shared by the Linux and Windows front ends:
//! music listening, the timer, and chat answers waiting to be shown as bubbles.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use fontdue::Font;

use crate::agent;
use crate::chat::{self, Chat, ChatEvent, Role};
use crate::config::Config;
use crate::perms::Perms;
use crate::music::Music;

pub struct TimerState {
    /// minutes chosen in the timer window
    pub mins: u32,
    end: Option<Instant>,
    length: u32,
}

impl TimerState {
    pub fn new() -> TimerState {
        TimerState { mins: 25, end: None, length: 0 }
    }
    pub fn start(&mut self, mins: u32, now: Instant) {
        self.mins = mins;
        self.length = mins;
        self.end = Some(now + Duration::from_secs(mins as u64 * 60));
    }
    pub fn stop(&mut self) {
        self.end = None;
    }
    pub fn running(&self) -> bool {
        self.end.is_some()
    }
    /// Seconds left, rounded up, while running.
    pub fn remaining(&self, now: Instant) -> Option<u64> {
        self.end.map(|e| {
            let left = e.saturating_duration_since(now);
            left.as_secs() + u64::from(left.subsec_nanos() > 0)
        })
    }
    /// Returns the timer's length in minutes once, when it runs out.
    pub fn take_done(&mut self, now: Instant) -> Option<u32> {
        match self.end {
            Some(e) if now >= e => {
                self.end = None;
                Some(self.length)
            }
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Events {
    /// the timer just ran out (its length in minutes)
    pub timer_done: Option<u32>,
    /// music started (true) or stopped (false)
    pub music_changed: Option<bool>,
    /// beats since the last poll
    pub beats: u32,
    /// the chat needs attention: an action waits for Allow, or one ran and awaits Yes/No
    pub pending_new: bool,
    /// the chat window should close now (an action is about to use the screen)
    pub close_chat: bool,
}

pub struct Services {
    music: Option<Music>,
    music_missing: bool,
    music_retry: Instant,
    music_active: bool,
    music_beats: u32,
    pub timer: TimerState,
    pub chat: Chat,
    queue: VecDeque<(String, u64)>,
    /// what the chat may do (edited in Settings > Permissions)
    pub perms: Perms,
    /// logical screen size, for mapping screenshot clicks (set by the window code)
    pub screen: (i32, i32),
    /// terminal program for visible commands (from the settings)
    pub terminal: String,
    /// ydotool's absolute range (0 = screen pixels)
    pub abs_range: u32,
    /// an allowed action, run shortly after the chat window has closed
    run_due: Option<(agent::Act, Instant, bool)>,
}

impl Services {
    pub fn new() -> Services {
        Services {
            music: None,
            music_missing: false,
            music_retry: Instant::now(),
            music_active: false,
            music_beats: 0,
            timer: TimerState::new(),
            chat: Chat::new(),
            queue: VecDeque::new(),
            perms: Perms::load(),
            screen: (1920, 1080),
            terminal: "kitty".into(),
            abs_range: 0,
            run_due: None,
        }
    }

    /// Call after the music setting or sensitivity changed.
    pub fn restart_music(&mut self) {
        self.music = None;
        self.music_missing = false;
        self.music_retry = Instant::now();
    }

    /// The user clicked Allow. The action runs a moment later, after the chat window has
    /// closed, so a screenshot doesn't show it and typing doesn't go into it.
    pub fn approve(&mut self) {
        if let Some(a) = self.chat.pending.take() {
            self.chat.notice = None;
            self.run_due = Some((a, Instant::now() + Duration::from_millis(700), false));
        }
    }

    /// The user clicked Deny (or closed things): forget the proposal.
    pub fn deny(&mut self) {
        if self.chat.pending.take().is_some() {
            self.chat.history.push((Role::Note, "You said no.".into()));
            self.chat.steps = 0;
            self.chat.notice = None;
        }
    }

    /// Run an allowed action. Returns true when the chat window should come back to ask
    /// whether it worked (only when he can't take screenshots to check for himself).
    fn run_action(&mut self, a: agent::Act, auto: bool) -> bool {
        let what = agent::describe(&a);
        let ctx = agent::Ctx { screen: self.screen, shot: self.chat.shot, terminal: self.terminal.clone(), abs_range: self.abs_range };
        match agent::run(&a, &ctx) {
            Ok(out) => {
                if let Some(sz) = out.size {
                    self.chat.shot = Some(sz);
                }
                self.chat.history.push((Role::Note, format!("Did: {what}")));
                if self.perms.screen || auto {
                    // he can look for himself, or it was auto-accepted (so no "did it work?"): carry on
                    let note = format!("Done: {what}. {}", out.text);
                    self.continue_with(&note, out.image);
                    false
                } else {
                    // only a command's output is worth passing on; "Typed it." is not
                    let result = if matches!(a, agent::Act::Shell(_)) { out.text } else { String::new() };
                    self.chat.confirm = Some((what, result));
                    self.chat.notice = None;
                    true
                }
            }
            Err(e) => {
                // nothing to confirm: tell the model it failed so it can try something else
                self.chat.history.push((Role::Note, format!("Failed: {what} ({e})")));
                self.continue_with(&format!("That failed: {e}"), None);
                false
            }
        }
    }

    /// The user says whether the last action worked; the model carries on from there.
    pub fn answer(&mut self, worked: bool) {
        let Some((what, out)) = self.chat.confirm.take() else { return };
        let out = if out.is_empty() { String::new() } else { format!(" Output: {out}") };
        let note = if worked {
            format!("The user says it worked ({what}).{out}")
        } else {
            format!("The user says it did NOT work ({what}).{out} Try something else or ask what they see.")
        };
        self.chat.history.push((Role::Note, if worked { "You said it worked.".into() } else { "You said it didn't work.".into() }));
        self.continue_with(&note, None);
    }

    fn continue_with(&mut self, note: &str, image: Option<String>) {
        self.chat.steps += 1;
        if self.chat.steps > agent::MAX_STEPS {
            self.chat.notice = Some("That's enough steps for one request. Ask again to continue.".into());
            self.enqueue("That's a lot of steps, so I'll stop here. Ask me again if you want me to go on.");
            return;
        }
        if let Err(e) = self.chat.follow_up(note, image) {
            self.chat.notice = Some(e.clone());
            self.enqueue(&e);
        }
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    /// The next chat bubble waiting to be shown: (text, seconds).
    pub fn next_bubble(&mut self) -> Option<(String, u64)> {
        self.queue.pop_front()
    }

    /// Put text on the bubble queue, split into bubble-sized pieces.
    pub fn enqueue(&mut self, text: &str) {
        for piece in chat::split_bubbles(text, 110) {
            let secs = chat::read_secs(&piece);
            self.queue.push_back((piece, secs));
        }
    }

    /// Check on everything. Call a few times a second.
    pub fn poll(&mut self, cfg: &Config, font: &Font) -> Events {
        let now = Instant::now();
        let mut ev = Events::default();

        // music
        if !cfg.music {
            self.music = None;
        } else if self.music.is_none() && !self.music_missing && now >= self.music_retry {
            self.music = Music::start(cfg.music_sens);
            if let Some(m) = &self.music {
                self.music_beats = m.beats();
            } else {
                self.music_missing = true; // parec isn't installed (or not Linux); don't keep trying
            }
        }
        let mut active = false;
        if let Some(m) = &self.music {
            if m.alive() {
                active = m.active();
                let b = m.beats();
                ev.beats = b.wrapping_sub(self.music_beats).min(8);
                self.music_beats = b;
            } else {
                self.music = None;
                self.music_retry = now + Duration::from_secs(15);
            }
        }
        if active != self.music_active {
            self.music_active = active;
            ev.music_changed = Some(active);
        }

        self.chat.provider = cfg.provider;
        self.chat.fallback = cfg.fallback;
        self.chat.vision = self.perms.screen;
        self.terminal = cfg.terminal.clone();
        self.abs_range = cfg.abs_range;

        // an allowed action is due
        if self.run_due.as_ref().is_some_and(|(_, at, _)| now >= *at) {
            if let Some((a, _, auto)) = self.run_due.take() {
                if cfg.agent && self.run_action(a, auto) {
                    ev.pending_new = true;
                }
            }
        }
        if !cfg.agent {
            self.chat.agent = false;
            self.chat.pending = None;
            self.chat.confirm = None;
            self.run_due = None;
        }

        // timer
        ev.timer_done = self.timer.take_done(now);

        // chat answers become bubbles
        while let Some(c) = self.chat.poll() {
            match c {
                ChatEvent::Reply(text) => {
                    let (say, act) = if self.chat.agent { agent::parse(&text, &self.perms) } else { (text, Ok(None)) };
                    let say = chat::clean(font, &say);
                    if !say.is_empty() {
                        self.chat.history.push((Role::Pet, say.clone()));
                        self.enqueue(&say);
                    }
                    match act {
                        Ok(Some(a)) if cfg.agent && agent::auto_ok(&a, &self.perms) => {
                            // simple and harmless: run it without asking
                            let uses_screen = !matches!(a, agent::Act::Shell(_) | agent::Act::Terminal(_) | agent::Act::OpenUrl(_));
                            let delay = if uses_screen { 700 } else { 0 };
                            self.run_due = Some((a, Instant::now() + Duration::from_millis(delay), true));
                            ev.close_chat = uses_screen;
                        }
                        Ok(Some(a)) => {
                            let d = agent::describe(&a);
                            self.chat.notice = Some(format!("I'd like to {d}. Allow?"));
                            self.enqueue("I'd like to use your desktop. Open the chat to allow or deny.");
                            self.chat.pending = Some(a);
                            ev.pending_new = true;
                        }
                        Ok(None) => self.chat.steps = 0,
                        Err(e) => {
                            self.chat.notice = Some(e.clone());
                            self.enqueue(&e);
                        }
                    }
                }
                ChatEvent::Error(msg) => self.enqueue(&msg),
            }
        }
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_counts_down_and_fires_once() {
        let mut t = TimerState::new();
        let t0 = Instant::now();
        assert!(!t.running() && t.remaining(t0).is_none());
        t.start(2, t0);
        assert_eq!(t.remaining(t0), Some(120));
        assert_eq!(t.remaining(t0 + Duration::from_millis(500)), Some(120)); // rounds up
        assert_eq!(t.remaining(t0 + Duration::from_secs(61)), Some(59));
        assert_eq!(t.take_done(t0 + Duration::from_secs(119)), None);
        assert_eq!(t.take_done(t0 + Duration::from_secs(120)), Some(2));
        assert_eq!(t.take_done(t0 + Duration::from_secs(121)), None); // only once
        assert!(!t.running());
        t.start(5, t0);
        t.stop();
        assert_eq!(t.take_done(t0 + Duration::from_secs(9999)), None);
    }

    #[test]
    fn long_answers_become_several_bubbles() {
        let mut s = Services::new();
        s.enqueue("First sentence is here. Second sentence follows right after it. Third one is a little longer than the others, and keeps going for a while so it needs room.");
        assert!(s.queue_len() >= 2);
        let (a, secs) = s.next_bubble().unwrap();
        assert!(a.chars().count() <= 110 && secs >= 3);
    }
}
