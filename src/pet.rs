//! Pet behaviour: a small state machine plus a tiny bit of physics.
//! Pure logic, no Wayland in here.

use crate::sprites::{DANCE_FIRST, DANCE_LEN, FACE_LEFT_FIRST, FACE_RIGHT_FIRST, JUMP_FIRST, STAND};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anim {
    Stand,
    WalkLeft,
    WalkRight,
    Dance,
    Jump,
    Fall,
    Drag,
}

pub struct Pet {
    /// Top-left of the sprite in logical pixels, relative to the output.
    pub x: f32,
    pub y: f32,
    vy: f32,
    vx: f32,
    anim: Anim,
    t: f32,
    dur: f32,
    // geometry
    w: f32,
    h: f32,
    out_w: f32,
    out_h: f32,
    floor_gap: f32,
    ground_y: f32,
    pub float: bool,
    pub walk: bool,
    music: bool,
    beat_idx: usize,
    since_beat: f32,
    /// walk speed multiplier
    pub speed: f32,
    float_y: f32,
    clock: f32,
}

impl Pet {
    pub fn new(w: i32, h: i32, out_w: i32, out_h: i32, floor_gap: i32) -> Self {
        let mut p = Pet {
            x: 0.0,
            y: 0.0,
            vy: 0.0,
            vx: 0.0,
            anim: Anim::Stand,
            t: 0.0,
            dur: 1.0,
            w: w as f32,
            h: h as f32,
            out_w: out_w as f32,
            out_h: out_h as f32,
            floor_gap: floor_gap as f32,
            ground_y: 0.0,
            float: false,
            walk: true,
            music: false,
            beat_idx: 0,
            since_beat: 0.0,
            speed: 1.0,
            float_y: 0.0,
            clock: 0.0,
        };
        p.set_screen(out_w, out_h, floor_gap);
        p.x = (p.out_w - p.w) * fastrand::f32();
        p.y = p.ground_y;
        p
    }

    pub fn set_size(&mut self, w: i32, h: i32) {
        self.w = w as f32;
        self.h = h as f32;
        self.set_screen(self.out_w as i32, self.out_h as i32, self.floor_gap as i32);
    }

    /// Music started or stopped: dance until it stops.
    pub fn set_music(&mut self, on: bool) {
        if on == self.music {
            return;
        }
        self.music = on;
        self.since_beat = 0.0;
        if on {
            if matches!(self.anim, Anim::Stand | Anim::WalkLeft | Anim::WalkRight | Anim::Dance) {
                self.enter(Anim::Dance, 1.0);
            }
        } else if self.anim == Anim::Dance {
            self.enter(Anim::Stand, 0.5);
        }
    }

    /// A beat in the music: step to the next dance pose.
    pub fn beat(&mut self) {
        if self.music {
            self.beat_idx = self.beat_idx.wrapping_add(1);
            self.since_beat = 0.0;
        }
    }

    pub fn set_walk(&mut self, on: bool) {
        self.walk = on;
        if !on && matches!(self.anim, Anim::WalkLeft | Anim::WalkRight) {
            self.enter(Anim::Stand, 1.0);
        }
    }

    pub fn set_float(&mut self, on: bool) {
        if on == self.float {
            return;
        }
        self.float = on;
        if on {
            self.float_y = (self.ground_y - self.h * 1.1).max(0.0);
            if matches!(self.anim, Anim::Jump | Anim::Fall) {
                self.enter(Anim::Stand, 0.5);
            }
        } else if self.y < self.ground_y - 1.0 && self.anim != Anim::Drag {
            self.vy = 0.0;
            self.vx = 0.0;
            self.enter(Anim::Fall, 10.0);
        }
    }

    pub fn set_screen(&mut self, out_w: i32, out_h: i32, floor_gap: i32) {
        self.out_w = out_w as f32;
        self.out_h = out_h as f32;
        self.floor_gap = floor_gap as f32;
        self.ground_y = (out_h - floor_gap) as f32 - self.h;
        self.float_y = self.float_y.min(self.ground_y).max(0.0);
        self.x = self.x.clamp(0.0, (self.out_w - self.w).max(0.0));
        if self.y > self.ground_y && self.anim != Anim::Drag {
            self.y = self.ground_y;
        }
        // floor lowered (or sprite shrunk) while standing: drop down to it
        if !self.float
            && matches!(self.anim, Anim::Stand | Anim::WalkLeft | Anim::WalkRight | Anim::Dance)
            && self.y < self.ground_y - 1.0
        {
            self.vy = 0.0;
            self.vx = 0.0;
            self.enter(Anim::Fall, 10.0);
        }
    }

    // ---- tuning, all relative to sprite height so it scales with --scale ----
    fn gravity(&self) -> f32 {
        self.h * 11.0
    }
    fn jump_speed(&self) -> f32 {
        (2.0 * self.gravity() * self.h * 0.6).sqrt()
    }
    fn walk_speed(&self) -> f32 {
        self.h * 0.45 * self.speed
    }

    fn enter(&mut self, anim: Anim, dur: f32) {
        self.anim = anim;
        self.t = 0.0;
        self.dur = dur;
    }

    fn pick_next(&mut self) {
        let r = fastrand::u32(0..100);
        // not walking: turn the "walk" share of the dice into standing around
        let r = if self.walk || r >= 50 { r } else { 80 + r % 20 };
        if r < 50 {
            // walk, away from the nearest wall more often than not
            let left = if self.x < 60.0 {
                false
            } else if self.x > self.out_w - self.w - 60.0 {
                true
            } else {
                fastrand::bool()
            };
            let a = if left { Anim::WalkLeft } else { Anim::WalkRight };
            self.enter(a, 2.0 + fastrand::f32() * 4.0);
        } else if r < 65 {
            self.hop();
        } else if r < 80 {
            self.enter(Anim::Dance, 2.5 + fastrand::f32() * 2.0);
        } else {
            self.enter(Anim::Stand, 1.5 + fastrand::f32() * 4.0);
        }
    }

    /// Jump (right click).
    pub fn hop(&mut self) {
        if matches!(self.anim, Anim::Jump | Anim::Fall | Anim::Drag) {
            return;
        }
        if self.float {
            self.enter(Anim::Dance, 1.6);
            return;
        }
        self.vy = -self.jump_speed();
        self.vx = match fastrand::u8(0..3) {
            0 => -self.walk_speed(),
            1 => self.walk_speed(),
            _ => 0.0,
        };
        self.enter(Anim::Jump, 10.0);
    }

    /// Dance (left click).
    pub fn dance(&mut self) {
        if matches!(self.anim, Anim::Jump | Anim::Fall | Anim::Drag) {
            return;
        }
        self.enter(Anim::Dance, 3.5);
    }

    /// Put him at (x, y) (top-left). Floats there, or falls to the floor.
    pub fn place(&mut self, x: f32, y: f32) {
        self.x = x.clamp(0.0, (self.out_w - self.w).max(0.0));
        self.y = y.clamp(0.0, self.ground_y);
        self.vx = 0.0;
        self.vy = 0.0;
        if self.float {
            self.float_y = self.y;
            self.enter(Anim::Stand, 0.5);
        } else if self.y < self.ground_y - 1.0 {
            self.enter(Anim::Fall, 10.0);
        } else {
            self.enter(Anim::Stand, 0.5);
        }
    }

    /// Move by a relative amount while being dragged.
    #[allow(dead_code)] // Wayland only
    pub fn drag_by(&mut self, dx: f32, dy: f32) {
        self.drag_to(self.x + dx, self.y + dy);
    }

    pub fn start_drag(&mut self) {
        self.vy = 0.0;
        self.vx = 0.0;
        self.enter(Anim::Drag, f32::MAX);
    }

    pub fn drag_to(&mut self, x: f32, y: f32) {
        self.x = x.clamp(0.0, (self.out_w - self.w).max(0.0));
        self.y = y.clamp(0.0, self.ground_y);
    }

    pub fn end_drag(&mut self) {
        self.vy = 0.0;
        self.vx = 0.0;
        if self.float {
            self.float_y = self.y;
            self.enter(Anim::Stand, 0.5);
        } else if self.y < self.ground_y - 1.0 {
            self.enter(Anim::Fall, 10.0);
        } else {
            self.enter(Anim::Stand, 0.5);
        }
    }

    pub fn is_active(&self) -> bool {
        self.anim != Anim::Stand || self.float
    }

    pub fn update(&mut self, dt: f32) {
        self.t += dt;
        self.clock += dt;
        if self.music && matches!(self.anim, Anim::Stand | Anim::WalkLeft | Anim::WalkRight) {
            self.enter(Anim::Dance, 1.0);
        }
        if self.float && !matches!(self.anim, Anim::Drag | Anim::Jump | Anim::Fall) {
            // ease towards the hover height and bob gently
            let target = self.float_y + (self.clock * 2.0).sin() * self.h * 0.04;
            self.y += (target - self.y) * (1.0 - (-6.0 * dt).exp());
        }
        match self.anim {
            Anim::Stand => {
                if self.t >= self.dur {
                    self.pick_next();
                }
            }
            Anim::WalkLeft | Anim::WalkRight => {
                let dir = if self.anim == Anim::WalkLeft { -1.0 } else { 1.0 };
                self.x += dir * self.walk_speed() * dt;
                let max_x = (self.out_w - self.w).max(0.0);
                if self.x <= 0.0 {
                    self.x = 0.0;
                    self.enter(Anim::WalkRight, self.dur - self.t);
                } else if self.x >= max_x {
                    self.x = max_x;
                    self.enter(Anim::WalkLeft, self.dur - self.t);
                }
                if self.t >= self.dur {
                    self.enter(Anim::Stand, 1.0 + fastrand::f32() * 3.0);
                }
            }
            Anim::Dance => {
                if self.music {
                    // no beats coming in: keep a gentle tempo of our own
                    self.since_beat += dt;
                    if self.since_beat > 0.5 {
                        self.beat_idx = self.beat_idx.wrapping_add(1);
                        self.since_beat = 0.0;
                    }
                } else if self.t >= self.dur {
                    self.enter(Anim::Stand, 1.0 + fastrand::f32() * 2.0);
                }
            }
            Anim::Jump | Anim::Fall => {
                self.vy += self.gravity() * dt;
                self.y += self.vy * dt;
                self.x = (self.x + self.vx * dt).clamp(0.0, (self.out_w - self.w).max(0.0));
                if self.y >= self.ground_y {
                    self.y = self.ground_y;
                    self.vy = 0.0;
                    self.vx = 0.0;
                    self.enter(Anim::Stand, 0.4 + fastrand::f32() * 1.5);
                }
            }
            Anim::Drag => {}
        }
        // landing or finishing a walk this tick: go straight back to dancing
        if self.music && matches!(self.anim, Anim::Stand | Anim::WalkLeft | Anim::WalkRight) {
            self.enter(Anim::Dance, 1.0);
        }
    }

    /// Index into the flat frame list (see `sprites`).
    pub fn frame(&self) -> usize {
        match self.anim {
            Anim::Stand if self.float => JUMP_FIRST + 2,
            Anim::Stand => STAND,
            // Sheets are named from the character's point of view:
            // "right.png" faces the viewer's left, "left.png" the viewer's right.
            Anim::WalkLeft => FACE_LEFT_FIRST + ((self.t / 0.22) as usize % 2),
            Anim::WalkRight => FACE_RIGHT_FIRST + ((self.t / 0.22) as usize % 2),
            Anim::Dance if self.music => DANCE_FIRST + self.beat_idx % DANCE_LEN,
            Anim::Dance => DANCE_FIRST + ((self.t / 0.16) as usize % DANCE_LEN),
            Anim::Jump => {
                let v0 = self.jump_speed();
                if self.vy < -0.35 * v0 {
                    JUMP_FIRST + 1
                } else if self.vy < 0.35 * v0 {
                    JUMP_FIRST + 2
                } else {
                    JUMP_FIRST + 3
                }
            }
            Anim::Fall => JUMP_FIRST + 3,
            Anim::Drag => JUMP_FIRST + 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pet_stays_on_screen_and_on_floor() {
        let mut p = Pet::new(128, 160, 1920, 1080, 0);
        for i in 0..60 * 600 {
            if i % 500 == 0 {
                p.hop();
            }
            p.update(1.0 / 60.0);
            assert!(p.x >= 0.0 && p.x <= 1920.0 - 128.0, "x out of range: {}", p.x);
            assert!(p.y <= 1080.0 - 160.0 + 0.01 && p.y >= -400.0, "y out of range: {}", p.y);
            assert!(p.frame() < 12);
        }
    }

    #[test]
    fn drop_after_drag_falls_to_floor() {
        let mut p = Pet::new(128, 160, 1920, 1080, 0);
        p.start_drag();
        p.drag_to(500.0, 100.0);
        p.end_drag();
        for _ in 0..600 {
            p.update(1.0 / 60.0);
        }
        assert!((p.y - 920.0).abs() < 0.01);
    }

    #[test]
    fn music_makes_him_dance_until_it_stops() {
        let mut p = Pet::new(128, 160, 1920, 1080, 0);
        // let him land first (he starts in the air)
        for _ in 0..300 {
            p.update(1.0 / 60.0);
        }
        p.set_music(true);
        for i in 0..600 {
            p.update(1.0 / 60.0);
            if i % 20 == 0 {
                p.beat();
            }
            let f = p.frame();
            assert!((DANCE_FIRST..DANCE_FIRST + DANCE_LEN).contains(&f), "frame {f} not a dance frame");
        }
        // beats step through the poses
        let a = p.frame();
        p.beat();
        assert_ne!(a, p.frame());
        p.set_music(false);
        for _ in 0..120 {
            p.update(1.0 / 60.0);
        }
        // back to normal behaviour: some non-dance frame shows up eventually
        let mut other = false;
        for _ in 0..60 * 60 {
            p.update(1.0 / 60.0);
            if !(DANCE_FIRST..DANCE_FIRST + DANCE_LEN).contains(&p.frame()) {
                other = true;
                break;
            }
        }
        assert!(other);
    }

    #[test]
    fn music_does_not_break_jumping_or_dragging() {
        let mut p = Pet::new(128, 160, 1920, 1080, 0);
        p.set_music(true);
        p.update(0.016);
        p.start_drag();
        p.drag_to(400.0, 100.0);
        for _ in 0..30 {
            p.update(0.016);
        }
        assert_eq!(p.y, 100.0); // still held
        p.end_drag();
        for _ in 0..600 {
            p.update(0.016);
        }
        assert!((p.y - 920.0).abs() < 0.01); // fell to the floor
    }
}
