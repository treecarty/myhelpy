//! Small pop-up windows with their own contents: the timer and the chat.
//! Both front ends (Linux and Windows) host these the same way: they draw `render`,
//! pass clicks to `action` and typing to `key`, and redraw when `signature` changes.

use std::time::Instant;

use fontdue::Font;

use crate::chat::Role;
use crate::config::{step, Config, TIMER_STEPS};
use crate::services::Services;
use crate::ui::{self, Action, Canvas, Hits, Panel, BLACK, DIM, GREY, WHITE};

pub enum Key {
    Char(char),
    Backspace,
    Enter,
    Escape,
    /// Ctrl+V
    Paste,
}

pub struct Reaction {
    pub redraw: bool,
    pub close: bool,
}

const NOTHING: Reaction = Reaction { redraw: false, close: false };
const REDRAW: Reaction = Reaction { redraw: true, close: false };
const CLOSE: Reaction = Reaction { redraw: false, close: true };

pub enum Dialog {
    Timer,
    Chat { input: String },
    /// tab: 0 commands, 1 programs, 2 action types
    Perms { tab: u8, page: usize, input: String, msg: String },
}

pub const TIMER_SIZE: (i32, i32) = (260, 176);
pub const CHAT_SIZE: (i32, i32) = (380, 430);
pub const PERMS_SIZE: (i32, i32) = (380, 430);
const PERM_ROWS: usize = 9;

fn mmss(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

impl Dialog {
    pub fn timer() -> Dialog {
        Dialog::Timer
    }
    pub fn perms() -> Dialog {
        Dialog::Perms { tab: 0, page: 0, input: String::new(), msg: String::new() }
    }
    pub fn chat() -> Dialog {
        Dialog::Chat { input: String::new() }
    }

    pub fn size(&self) -> (i32, i32) {
        match self {
            Dialog::Timer => TIMER_SIZE,
            Dialog::Chat { .. } => CHAT_SIZE,
            Dialog::Perms { .. } => PERMS_SIZE,
        }
    }

    /// Changes whenever what the window shows changes (so the front end knows to redraw).
    pub fn signature(&self, svc: &Services, now: Instant) -> u64 {
        match self {
            Dialog::Timer => svc.timer.remaining(now).map_or(0, |s| s + 1) * 1000 + svc.timer.mins as u64,
            Dialog::Perms { tab, page, input, msg } => {
                let p = &svc.perms;
                let mut h = *tab as u64 * 1000 + *page as u64 + p.cmds.len() as u64 * 7 + p.apps.len() as u64 * 13 + p.auto_cmds.len() as u64 * 101 + p.auto_apps.len() as u64 * 211;
                for b in [p.typing, p.keys, p.links, p.programs, p.commands, p.terminal, p.screen, p.mouse, p.auto, p.auto_typing, p.auto_keys, p.auto_links, p.auto_terminal, p.auto_screen, p.auto_mouse] {
                    h = h * 2 + u64::from(b);
                }
                (h * 31 + input.len() as u64) * 31 + msg.len() as u64
            }
            Dialog::Chat { input } => {
                let c = &svc.chat;
                let mut h = c.history.len() as u64 * 7 + u64::from(c.busy) * 3 + u64::from(c.has_key());
                h = h * 3 + u64::from(c.pending.is_some()) + 2 * u64::from(c.confirm.is_some());
                h = h * 31 + c.notice.as_ref().map_or(0, |n| n.len() as u64);
                h * 31 + input.len() as u64
            }
        }
    }

    // ---------------------------------------------------------------- drawing

    pub fn render(&self, font: &Font, bs: i32, svc: &Services, now: Instant) -> Panel {
        match self {
            Dialog::Timer => render_timer(font, bs, svc, now),
            Dialog::Chat { input } => render_chat(font, bs, svc, input),
            Dialog::Perms { tab, page, input, msg } => render_perms(font, bs, svc, *tab, *page, input, msg),
        }
    }

    // ---------------------------------------------------------------- input

    pub fn action(&mut self, a: Action, svc: &mut Services, cfg: &Config) -> Reaction {
        match (self, a) {
            (_, Action::DlgClose) => CLOSE,
            (Dialog::Timer, Action::TimerDec | Action::TimerInc) => {
                if !svc.timer.running() {
                    svc.timer.mins = step(TIMER_STEPS, svc.timer.mins, a == Action::TimerInc);
                }
                REDRAW
            }
            (Dialog::Timer, Action::TimerStart) => {
                let m = svc.timer.mins;
                svc.timer.start(m, Instant::now());
                REDRAW
            }
            (Dialog::Timer, Action::TimerStop) => {
                svc.timer.stop();
                REDRAW
            }
            (Dialog::Chat { input }, Action::ChatSend) => send(input, svc, cfg),
            (Dialog::Chat { .. }, Action::ChatPasteKey) => {
                svc.chat.paste_key();
                REDRAW
            }
            (Dialog::Chat { .. }, Action::ChatForgetKey) => {
                svc.chat.forget_key();
                REDRAW
            }
            (Dialog::Chat { .. }, Action::ChatAllow) => {
                svc.approve();
                CLOSE
            }
            (Dialog::Chat { .. }, Action::ChatDeny) => {
                svc.deny();
                REDRAW
            }
            (Dialog::Chat { .. }, Action::ChatYes) => {
                svc.answer(true);
                REDRAW
            }
            (Dialog::Chat { .. }, Action::ChatNo) => {
                svc.answer(false);
                REDRAW
            }
            (Dialog::Perms { tab, page, input, msg }, a) => perms_action(tab, page, input, msg, a, svc),
            (Dialog::Chat { .. }, Action::ChatClear) => {
                svc.chat.clear();
                REDRAW
            }
            _ => NOTHING,
        }
    }

    pub fn key(&mut self, k: Key, svc: &mut Services, cfg: &Config) -> Reaction {
        match (self, k) {
            (_, Key::Escape) => CLOSE,
            // while an action waits for Allow, typing does nothing (only the buttons decide)
            (Dialog::Chat { .. }, _) if svc.chat.pending.is_some() || svc.chat.confirm.is_some() => NOTHING,
            (Dialog::Perms { tab, page, input, msg }, k) => perms_key(tab, page, input, msg, k, svc),
            (Dialog::Chat { input }, Key::Char(c)) => {
                if !c.is_control() && input.chars().count() < 300 {
                    input.push(c);
                }
                REDRAW
            }
            (Dialog::Chat { input }, Key::Backspace) => {
                input.pop();
                REDRAW
            }
            (Dialog::Chat { input }, Key::Paste) => {
                if let Some(t) = crate::clipboard::read_oneline() {
                    for c in t.chars() {
                        if input.chars().count() < 300 {
                            input.push(c);
                        }
                    }
                }
                REDRAW
            }
            (Dialog::Chat { input }, Key::Enter) => send(input, svc, cfg),
            _ => NOTHING,
        }
    }
}

fn send(input: &mut String, svc: &mut Services, cfg: &Config) -> Reaction {
    let text = input.trim().to_string();
    if text.is_empty() {
        return NOTHING;
    }
    svc.chat.agent = cfg.agent;
    svc.chat.fallback = cfg.fallback;
    svc.chat.prompt = crate::agent::prompt(&svc.perms, &cfg.terminal);
    svc.chat.provider = cfg.provider;
    match svc.chat.send(&text, cfg.model()) {
        Ok(()) => input.clear(),
        Err(e) => svc.chat.notice = Some(e),
    }
    REDRAW
}

// ------------------------------------------------------------------ timer window

fn render_timer(font: &Font, bs: i32, svc: &Services, now: Instant) -> Panel {
    let (w, h) = TIMER_SIZE;
    let mut cv = Canvas::new(w, h, bs);
    let mut hits: Hits = Vec::new();
    cv.fill(0, 0, w, h, WHITE);
    cv.outline(0, 0, w, h);
    cv.text(font, "Timer", 10.0, 21.0, 15.0, BLACK);
    cv.fill(0, 29, w, 1, BLACK);

    let running = svc.timer.running();
    let secs = svc.timer.remaining(now).unwrap_or(svc.timer.mins as u64 * 60);
    let big = mmss(secs);
    let tw = cv.width(font, &big, 38.0);
    cv.text(font, &big, (w as f32 - tw) / 2.0, 80.0, 38.0, if running { BLACK } else { DIM });
    let note = if running { "running" } else { "ready" };
    let nw = cv.width(font, note, 12.0);
    cv.text(font, note, (w as f32 - nw) / 2.0, 98.0, 12.0, DIM);

    // minutes stepper (locked while running)
    let y = 110;
    cv.text(font, "Minutes", 10.0, y as f32 + 16.0, 13.0, if running { DIM } else { BLACK });
    let plus_x = w - 10 - 22;
    let minus_x = plus_x - 70 - 22;
    if running {
        for (x, l) in [(minus_x, "-"), (plus_x, "+")] {
            cv.outline(x, y + 1, 22, 20);
            let lw = cv.width(font, l, 13.0);
            cv.text(font, l, x as f32 + (22.0 - lw) / 2.0, y as f32 + 16.0, 13.0, DIM);
        }
    } else {
        ui::button(&mut cv, &mut hits, font, minus_x, y + 1, 22, 20, "-", Action::TimerDec);
        ui::button(&mut cv, &mut hits, font, plus_x, y + 1, 22, 20, "+", Action::TimerInc);
    }
    let val = format!("{}", svc.timer.mins);
    let vw = cv.width(font, &val, 13.0);
    cv.text(font, &val, (minus_x + 22) as f32 + (70.0 - vw) / 2.0, y as f32 + 16.0, 13.0, if running { DIM } else { BLACK });

    let bw = (w - 30) / 2;
    let by = 142;
    if running {
        ui::button(&mut cv, &mut hits, font, 10, by, bw, 24, "Stop", Action::TimerStop);
    } else {
        ui::button(&mut cv, &mut hits, font, 10, by, bw, 24, "Start", Action::TimerStart);
    }
    ui::button(&mut cv, &mut hits, font, 20 + bw, by, bw, 24, "Close", Action::DlgClose);
    Panel { canvas: cv, hits }
}

// ------------------------------------------------------------------ permissions window

const ACTION_LABELS: [&str; 8] = [
    "Typing text",
    "Pressing keys",
    "Opening links",
    "Starting programs",
    "Running commands",
    "Terminal window",
    "Screenshots",
    "Mouse clicks",
];

/// Which flag a PermToggle number means: 0..=7 allow, 8 master auto switch, 10.. auto per kind.
fn perms_flag(p: &mut crate::perms::Perms, i: u8) -> &mut bool {
    match i {
        0 => &mut p.typing,
        1 => &mut p.keys,
        2 => &mut p.links,
        3 => &mut p.programs,
        4 => &mut p.commands,
        5 => &mut p.terminal,
        6 => &mut p.screen,
        7 => &mut p.mouse,
        8 => &mut p.auto,
        10 => &mut p.auto_typing,
        11 => &mut p.auto_keys,
        12 => &mut p.auto_links,
        15 => &mut p.auto_terminal,
        16 => &mut p.auto_screen,
        _ => &mut p.auto_mouse,
    }
}

fn perms_list(p: &crate::perms::Perms, tab: u8) -> &Vec<String> {
    if tab == 0 { &p.cmds } else { &p.apps }
}

fn perms_action(tab: &mut u8, page: &mut usize, input: &mut String, msg: &mut String, a: Action, svc: &mut Services) -> Reaction {
    msg.clear();
    match a {
        Action::PermTab(t) => {
            *tab = t;
            *page = 0;
            input.clear();
        }
        Action::PermToggle(i) => {
            let f = perms_flag(&mut svc.perms, i);
            *f = !*f;
            svc.perms.save();
        }
        Action::PermDel(i) => {
            if *tab == 0 {
                svc.perms.remove_cmd(i);
            } else {
                svc.perms.remove_app(i);
            }
            svc.perms.save();
            let n = perms_list(&svc.perms, *tab).len();
            *page = (*page).min(n.saturating_sub(1) / PERM_ROWS);
        }
        Action::PermAuto(i) => {
            if *tab == 0 {
                svc.perms.toggle_auto_cmd(i);
            } else {
                svc.perms.toggle_auto_app(i);
            }
            svc.perms.save();
        }
        Action::PermAdd => return perms_add(tab, page, input, msg, svc),
        Action::PermPrev => *page = page.saturating_sub(1),
        Action::PermNext => {
            let n = perms_list(&svc.perms, *tab).len();
            *page = (*page + 1).min(n.saturating_sub(1) / PERM_ROWS);
        }
        Action::PermReset => {
            svc.perms = crate::perms::Perms::defaults();
            svc.perms.save();
            *page = 0;
            *msg = "Back to the default permissions.".into();
        }
        _ => return NOTHING,
    }
    REDRAW
}

fn perms_add(tab: &mut u8, page: &mut usize, input: &mut String, msg: &mut String, svc: &mut Services) -> Reaction {
    if *tab > 1 || input.trim().is_empty() {
        return NOTHING;
    }
    let r = if *tab == 0 { svc.perms.add_cmd(input) } else { svc.perms.add_app(input) };
    match r {
        Ok(()) => {
            svc.perms.save();
            input.clear();
            let n = perms_list(&svc.perms, *tab).len();
            *page = n.saturating_sub(1) / PERM_ROWS;
        }
        Err(e) => *msg = e,
    }
    REDRAW
}

fn perms_key(tab: &mut u8, page: &mut usize, input: &mut String, msg: &mut String, k: Key, svc: &mut Services) -> Reaction {
    if *tab > 1 {
        return NOTHING;
    }
    match k {
        Key::Char(c) => {
            if !c.is_control() && input.chars().count() < 60 {
                input.push(c);
            }
        }
        Key::Backspace => {
            input.pop();
        }
        Key::Paste => {
            if let Some(t) = crate::clipboard::read_oneline() {
                input.extend(t.chars().take(60usize.saturating_sub(input.chars().count())));
            }
        }
        Key::Enter => return perms_add(tab, page, input, msg, svc),
        Key::Escape => return CLOSE,
    }
    msg.clear();
    REDRAW
}

fn render_perms(font: &Font, bs: i32, svc: &Services, tab: u8, page: usize, input: &str, msg: &str) -> Panel {
    let (w, h) = PERMS_SIZE;
    let mut cv = Canvas::new(w, h, bs);
    let mut hits: Hits = Vec::new();
    cv.fill(0, 0, w, h, WHITE);
    cv.outline(0, 0, w, h);
    cv.text(font, "Permissions", 10.0, 21.0, 15.0, BLACK);
    let sub = "desktop control only";
    let sw = cv.width(font, sub, 12.0);
    cv.text(font, sub, w as f32 - 10.0 - sw, 21.0, 12.0, DIM);
    cv.fill(0, 29, w, 1, BLACK);

    // tabs
    let tw = (w - 20 - 8) / 3;
    for (i, label) in ["Commands", "Programs", "Actions"].iter().enumerate() {
        let x = 10 + i as i32 * (tw + 4);
        if tab as usize == i {
            cv.fill(x, 36, tw, 24, BLACK);
            let lw = cv.width(font, label, 13.0);
            cv.text(font, label, x as f32 + (tw as f32 - lw) / 2.0, 53.0, 13.0, WHITE);
        } else {
            ui::button(&mut cv, &mut hits, font, x, 36, tw, 24, label, Action::PermTab(i as u8));
        }
    }

    let by = 380;
    if tab == 2 {
        let p = &svc.perms;
        let allow = [p.typing, p.keys, p.links, p.programs, p.commands, p.terminal, p.screen, p.mouse];
        // auto flag per row (None = decided per command/program in their tabs)
        let auto = [Some((10u8, p.auto_typing)), Some((11, p.auto_keys)), Some((12, p.auto_links)), None, None, Some((15, p.auto_terminal)), Some((16, p.auto_screen)), Some((17, p.auto_mouse))];
        let (ax, ux) = (w - 90, w - 40);
        cv.text(font, "Allow", ax as f32 - 8.0, 74.0, 12.0, DIM);
        cv.text(font, "Auto", ux as f32 - 4.0, 74.0, 12.0, DIM);
        let tick = |cv: &mut Canvas, hits: &mut Hits, x: i32, y: i32, on: bool, id: u8| {
            cv.outline(x, y + 4, 14, 14);
            if on {
                cv.fill(x + 3, y + 7, 8, 8, BLACK);
            }
            hits.push(((x as f32 - 4.0, y as f32, 22.0, 22.0), Action::PermToggle(id)));
        };
        for (i, label) in ACTION_LABELS.iter().enumerate() {
            let y = 80 + i as i32 * 24;
            cv.text(font, label, 12.0, y as f32 + 16.0, 13.0, BLACK);
            tick(&mut cv, &mut hits, ax, y, allow[i], i as u8);
            match auto[i] {
                Some((id, on)) => tick(&mut cv, &mut hits, ux, y, on, id),
                None => cv.text(font, "per item", ux as f32 - 20.0, y as f32 + 15.0, 11.0, DIM),
            }
            cv.fill(10, y + 23, w - 20, 1, GREY);
        }
        let y = 80 + 8 * 24 + 6;
        ui::checkbox(&mut cv, &mut hits, font, w, y, "Auto-accept ON (master switch)", p.auto, Action::PermToggle(8));
        let y = y + 30;
        cv.text(font, "With the master switch off, everything asks.", 10.0, y as f32 + 4.0, 12.0, DIM);
        cv.text(font, "Auto actions run without Allow and without", 10.0, y as f32 + 18.0, 12.0, DIM);
        cv.text(font, "asking \"Did that work?\". Commands and programs", 10.0, y as f32 + 32.0, 12.0, DIM);
        cv.text(font, "get their own Auto box in their tabs (rm too).", 10.0, y as f32 + 46.0, 12.0, DIM);
        if !msg.is_empty() {
            cv.text(font, msg, 10.0, y as f32 + 64.0, 12.0, BLACK);
        }
        ui::button(&mut cv, &mut hits, font, 10, by, 110, 24, "Reset all", Action::PermReset);
        ui::button(&mut cv, &mut hits, font, w - 10 - 64, by, 64, 24, "Close", Action::DlgClose);
        return Panel { canvas: cv, hits };
    }

    let help = if tab == 0 {
        "Allowed commands (first words). Black auto = no asking."
    } else {
        "Allowed programs. Black auto = starts without asking."
    };
    cv.text(font, help, 10.0, 76.0, 12.0, DIM);
    let list = perms_list(&svc.perms, tab);
    let pages = list.len().saturating_sub(1) / PERM_ROWS + 1;
    let page = page.min(pages - 1);
    let top = 84;
    for (n, (idx, item)) in list.iter().enumerate().skip(page * PERM_ROWS).take(PERM_ROWS).enumerate() {
        let y = top + n as i32 * 24;
        let is_auto = if tab == 0 { svc.perms.auto_cmds.contains(item) } else { svc.perms.auto_apps.contains(item) };
        cv.text(font, item, 12.0, y as f32 + 16.0, 13.0, BLACK);
        ui::button(&mut cv, &mut hits, font, w - 10 - 22, y + 1, 22, 20, "x", Action::PermDel(idx));
        let (bx, bw) = (w - 10 - 22 - 6 - 48, 48);
        if is_auto {
            cv.fill(bx, y + 1, bw, 20, BLACK);
            let lw = cv.width(font, "auto", 12.0);
            cv.text(font, "auto", bx as f32 + (bw as f32 - lw) / 2.0, y as f32 + 15.0, 12.0, WHITE);
            hits.push(((bx as f32, y as f32 + 1.0, bw as f32, 20.0), Action::PermAuto(idx)));
        } else {
            ui::button(&mut cv, &mut hits, font, bx, y + 1, bw, 20, "auto", Action::PermAuto(idx));
        }
        cv.fill(10, y + 23, w - 20, 1, GREY);
    }
    if list.is_empty() {
        cv.text(font, "(empty: nothing is allowed here)", 12.0, top as f32 + 16.0, 13.0, DIM);
    }
    // page buttons
    if pages > 1 {
        let y = top + PERM_ROWS as i32 * 24 + 2;
        ui::button(&mut cv, &mut hits, font, 10, y, 24, 20, "<", Action::PermPrev);
        ui::button(&mut cv, &mut hits, font, 40, y, 24, 20, ">", Action::PermNext);
        cv.text(font, &format!("{}/{}", page + 1, pages), 72.0, y as f32 + 15.0, 12.0, DIM);
    }
    if !msg.is_empty() {
        let lines = ui::wrap(&cv, font, msg, 12.0, (w - 20) as f32);
        for (i, l) in lines.iter().take(2).enumerate() {
            cv.text(font, l, 10.0, (top + PERM_ROWS as i32 * 24 + 30 + i as i32 * 13) as f32, 12.0, BLACK);
        }
    }
    // input
    let iy = 346;
    cv.outline(10, iy, w - 20, 26);
    if input.is_empty() {
        let hint = if tab == 0 { "Type a command to allow, press Enter" } else { "Type a program name, press Enter" };
        cv.text(font, hint, 16.0, iy as f32 + 18.0, 13.0, DIM);
        cv.fill(16, iy + 5, 1, 16, BLACK);
    } else {
        cv.text(font, input, 16.0, iy as f32 + 18.0, 13.0, BLACK);
        let cx = 16 + cv.width(font, input, 13.0).ceil() as i32 + 1;
        cv.fill(cx, iy + 5, 1, 16, BLACK);
    }
    ui::button(&mut cv, &mut hits, font, 10, by, 64, 24, "Add", Action::PermAdd);
    ui::button(&mut cv, &mut hits, font, 80, by, 110, 24, "Reset all", Action::PermReset);
    ui::button(&mut cv, &mut hits, font, w - 10 - 64, by, 64, 24, "Close", Action::DlgClose);
    Panel { canvas: cv, hits }
}

// ------------------------------------------------------------------ chat window

fn render_chat(font: &Font, bs: i32, svc: &Services, input: &str) -> Panel {
    let (w, h) = CHAT_SIZE;
    let mut cv = Canvas::new(w, h, bs);
    let mut hits: Hits = Vec::new();
    let chat = &svc.chat;
    let has_key = chat.has_key();

    cv.fill(0, 0, w, h, WHITE);
    cv.outline(0, 0, w, h);
    cv.text(font, "Chat", 10.0, 21.0, 15.0, BLACK);
    let prov = chat.provider;
    let status = if has_key { format!("{}: key saved", prov.name()) } else { format!("{}: key not set", prov.name()) };
    let sw = cv.width(font, &status, 12.0);
    cv.text(font, &status, w as f32 - 10.0 - sw, 21.0, 12.0, DIM);
    cv.fill(0, 29, w, 1, BLACK);

    // conversation (newest at the bottom)
    let area_top = 36;
    let area_h = 270;
    let line_h = 16;
    let text_w = (w - 20) as f32;
    if !has_key && chat.history.is_empty() {
        let help = [
            format!("To chat you need a free {} API key:", prov.name()),
            format!("1. Open {}", prov.keys_page()),
            "2. Create a key and copy it".to_string(),
            "3. Click \"Paste key\" below".to_string(),
            String::new(),
            format!("Your messages are sent to {} to get answers.", prov.name()),
            "The free plan has limits. Switch service in Settings.".to_string(),
        ];
        for (i, l) in help.iter().enumerate() {
            cv.text(font, l, 10.0, (area_top + 14 + i as i32 * 18) as f32, 13.0, if i == 0 { BLACK } else { DIM });
        }
    } else {
        let mut lines: Vec<(String, bool)> = Vec::new();
        for (role, text) in &chat.history {
            let (who, user) = match role {
                Role::User => ("You: ", true),
                Role::Pet => ("MyHelpy: ", false),
                Role::Note => ("* ", false),
            };
            for (i, l) in ui::wrap(&cv, font, &format!("{who}{text}"), 13.0, text_w).into_iter().enumerate() {
                // indent continuation lines slightly by marking them
                lines.push((if i == 0 { l } else { format!("   {l}") }, user));
            }
        }
        if chat.busy {
            lines.push(("MyHelpy is thinking...".to_string(), false));
        }
        let fit = (area_h / line_h) as usize;
        let skip = lines.len().saturating_sub(fit);
        for (i, (l, user)) in lines.iter().skip(skip).enumerate() {
            let ink = if *user { BLACK } else { [70, 70, 70, 255] };
            cv.text(font, l, 10.0, (area_top + 13 + i as i32 * line_h) as f32, 13.0, ink);
        }
    }

    // an action waiting for Allow, or waiting to hear if it worked: shown in a box
    let mut note_text = chat.notice.clone();
    let ask: Option<(&str, String)> = if let Some(p) = &chat.pending {
        let title = if crate::agent::is_dangerous(p) { "Allow this? It can't be undone" } else { "Allow this?" };
        Some((title, format!("MyHelpy wants to {}", crate::agent::describe(p))))
    } else if let Some((what, out)) = &chat.confirm {
        let out = if out.is_empty() { String::new() } else { format!(" It printed: {out}") };
        Some(("Did that work?", format!("I tried to {what}.{out}")))
    } else {
        None
    };
    if let Some((title, msg)) = &ask {
        let lines: Vec<String> = ui::wrap(&cv, font, msg, 13.0, text_w - 16.0).into_iter().take(9).collect();
        let bh = 24 + lines.len() as i32 * 16 + 18;
        let by = area_top + area_h - bh;
        cv.fill(10, by, w - 20, bh, WHITE);
        cv.outline(10, by, w - 20, bh);
        cv.text(font, title, 18.0, by as f32 + 17.0, 13.0, BLACK);
        for (i, l) in lines.iter().enumerate() {
            cv.text(font, l, 18.0, (by + 34 + i as i32 * 16) as f32, 13.0, BLACK);
        }
        note_text = None;
    }

    // notice line
    cv.fill(0, area_top + area_h + 2, w, 1, GREY);
    if let Some(n) = &note_text {
        for (i, l) in ui::wrap(&cv, font, n, 12.0, text_w).into_iter().take(2).enumerate() {
            cv.text(font, &l, 10.0, (area_top + area_h + 17 + i as i32 * 14) as f32, 12.0, BLACK);
        }
    }

    // input box
    let iy = 346;
    cv.outline(10, iy, w - 20, 26);
    let max_w = (w - 20 - 14) as f32;
    if input.is_empty() {
        let hint = if has_key { "Type a message, press Enter" } else { "Paste your key first" };
        cv.text(font, hint, 16.0, iy as f32 + 18.0, 13.0, DIM);
        cv.fill(16, iy + 5, 1, 16, BLACK);
    } else {
        let mut chars: Vec<char> = input.chars().collect();
        while !chars.is_empty() && cv.width(font, &chars.iter().collect::<String>(), 13.0) > max_w {
            chars.remove(0);
        }
        let shown: String = chars.into_iter().collect();
        cv.text(font, &shown, 16.0, iy as f32 + 18.0, 13.0, BLACK);
        let cx = 16 + cv.width(font, &shown, 13.0).ceil() as i32 + 1;
        cv.fill(cx, iy + 5, 1, 16, BLACK);
    }

    // buttons
    let by = iy + 34;
    if chat.pending.is_some() || chat.confirm.is_some() {
        let (yes, no, ya, na) = if chat.pending.is_some() {
            ("Allow", "Deny", Action::ChatAllow, Action::ChatDeny)
        } else {
            ("Yes", "No", Action::ChatYes, Action::ChatNo)
        };
        ui::button(&mut cv, &mut hits, font, 10, by, 80, 24, yes, ya);
        ui::button(&mut cv, &mut hits, font, 96, by, 80, 24, no, na);
        ui::button(&mut cv, &mut hits, font, w - 10 - 64, by, 64, 24, "Close", Action::DlgClose);
        return Panel { canvas: cv, hits };
    }
    ui::button(&mut cv, &mut hits, font, 10, by, 64, 24, "Send", Action::ChatSend);
    ui::button(&mut cv, &mut hits, font, 80, by, 84, 24, "Paste key", Action::ChatPasteKey);
    if has_key {
        ui::button(&mut cv, &mut hits, font, 170, by, 86, 24, "Forget key", Action::ChatForgetKey);
    }
    ui::button(&mut cv, &mut hits, font, w - 10 - 64 - 4 - 56, by, 56, 24, "Clear", Action::ChatClear);
    ui::button(&mut cv, &mut hits, font, w - 10 - 64, by, 64, 24, "Close", Action::DlgClose);
    Panel { canvas: cv, hits }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_dialog_flow() {
        let cfg = Config::default();
        let mut svc = Services::new();
        let mut d = Dialog::timer();
        assert_eq!(svc.timer.mins, 25);
        d.action(Action::TimerDec, &mut svc, &cfg);
        assert_eq!(svc.timer.mins, 20);
        d.action(Action::TimerStart, &mut svc, &cfg);
        assert!(svc.timer.running());
        d.action(Action::TimerInc, &mut svc, &cfg); // locked while running
        assert_eq!(svc.timer.mins, 20);
        d.action(Action::TimerStop, &mut svc, &cfg);
        assert!(!svc.timer.running());
        assert!(d.action(Action::DlgClose, &mut svc, &cfg).close);
        assert!(d.key(Key::Escape, &mut svc, &cfg).close);
    }

    #[test]
    fn chat_typing_and_send_without_key_gives_notice() {
        let cfg = Config::default();
        let mut svc = Services::new();
        let mut d = Dialog::chat();
        for c in "hi".chars() {
            d.key(Key::Char(c), &mut svc, &cfg);
        }
        d.key(Key::Char('\u{7}'), &mut svc, &cfg); // control chars ignored
        d.key(Key::Backspace, &mut svc, &cfg);
        d.key(Key::Char('o'), &mut svc, &cfg);
        match &d {
            Dialog::Chat { input } => assert_eq!(input, "ho"),
            _ => unreachable!(),
        }
        if !svc.chat.has_key() {
            d.key(Key::Enter, &mut svc, &cfg);
            assert!(svc.chat.notice.as_ref().unwrap().contains("key"));
            // the text stays so nothing is lost
            match &d {
                Dialog::Chat { input } => assert_eq!(input, "ho"),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn dialogs_render_inside_their_size() {
        let font = ui::load_font();
        let svc = Services::new();
        let now = Instant::now();
        for d in [Dialog::timer(), Dialog::chat()] {
            let (w, h) = d.size();
            let p = d.render(&font, 2, &svc, now);
            assert_eq!((p.canvas.w, p.canvas.h), (w * 2, h * 2));
            assert!(p.hits.iter().all(|((x, y, bw, bh), _)| *x >= 0.0 && *y >= 0.0 && x + bw <= w as f32 && y + bh <= h as f32));
        }
    }

    #[test]
    fn dump_dialogs() {
        let Ok(dir) = std::env::var("UI_OUT") else { return };
        let font = ui::load_font();
        let mut svc = Services::new();
        let now = Instant::now();
        svc.timer.start(25, now);
        let t = Dialog::timer().render(&font, 2, &svc, now + std::time::Duration::from_secs(95));
        save(&t.canvas, &format!("{dir}/timer.png"));
        svc.chat.history.push((Role::User, "Hi! What do you do all day on my screen?".into()));
        svc.chat.history.push((Role::Pet, "I wander along the bottom, dance when music plays, and remind you to drink water.".into()));
        svc.chat.history.push((Role::User, "Nice".into()));
        svc.chat.busy = true;
        svc.chat.pending = Some(crate::agent::Act::Type("hello world".into()));
        svc.chat.notice = Some("Groq says I'm talking too much (rate limit). Try again in a minute.".into());
        let c = Dialog::Chat { input: "tell me a joke".into() }.render(&font, 2, &svc, now);
        save(&c.canvas, &format!("{dir}/chat.png"));
        svc.chat.pending = None;
        svc.chat.confirm = Some(("run: niri msg action focus-workspace 2".into(), String::new()));
        let c = Dialog::Chat { input: String::new() }.render(&font, 2, &svc, now);
        save(&c.canvas, &format!("{dir}/confirm.png"));
        let p = Dialog::Perms { tab: 0, page: 0, input: "ip addr".into(), msg: String::new() }.render(&font, 2, &svc, now);
        save(&p.canvas, &format!("{dir}/perms.png"));
        let p = Dialog::Perms { tab: 2, page: 0, input: String::new(), msg: String::new() }.render(&font, 2, &svc, now);
        save(&p.canvas, &format!("{dir}/perms_actions.png"));
    }

    fn save(cv: &Canvas, path: &str) {
        let mut img = image::RgbaImage::from_pixel(cv.w as u32, cv.h as u32, image::Rgba([120, 160, 120, 255]));
        for (n, p) in cv.data.chunks_exact(4).enumerate() {
            let (x, y) = (n as u32 % cv.w as u32, n as u32 / cv.w as u32);
            let a = p[3] as u32;
            let over = |c: u8, bg: u32| (c as u32 + bg * (255 - a) / 255).min(255) as u8;
            img.put_pixel(x, y, image::Rgba([over(p[2], 120), over(p[1], 160), over(p[0], 120), 255]));
        }
        img.save(path).unwrap();
    }
}
