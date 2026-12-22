//! Music reaction (Linux): listen to the level of whatever the speakers are playing, using
//! `parec` (PulseAudio / PipeWire) on the default output's monitor. Only the loudness is
//! used; nothing is recorded or stored. On Windows this feature is not available.

use std::collections::VecDeque;

/// Turns a stream of loudness values (one per 50 ms) into "music is playing" and beats.
pub struct Analyzer {
    thr: f32,
    avg: f32,
    t: f32,
    last_loud: f32,
    last_beat: f32,
    hist: VecDeque<bool>,
    pub active: bool,
}

impl Analyzer {
    /// `sens` is a percent: 100 = normal, higher reacts to quieter music.
    pub fn new(sens: u32) -> Analyzer {
        Analyzer {
            thr: 0.01 * 100.0 / sens.max(1) as f32,
            avg: 0.0,
            t: 0.0,
            last_loud: -10.0,
            last_beat: -10.0,
            hist: VecDeque::new(),
            active: false,
        }
    }

    /// `rms` is 0..1 loudness of the last `dt` seconds. Returns true on a beat.
    pub fn feed(&mut self, rms: f32, dt: f32) -> bool {
        self.t += dt;
        let loud = rms > self.thr;
        self.hist.push_back(loud);
        if self.hist.len() > 20 {
            self.hist.pop_front();
        }
        if loud {
            self.last_loud = self.t;
        }
        if !self.active {
            // about 60% of the last second must be loud, so short dings don't count
            if self.hist.iter().filter(|&&b| b).count() >= 12 {
                self.active = true;
            }
        } else if self.t - self.last_loud > 2.0 {
            self.active = false;
            self.hist.clear();
        }
        let beat = self.active && loud && rms > self.avg * 1.3 && self.t - self.last_beat > 0.28;
        if beat {
            self.last_beat = self.t;
        }
        self.avg = self.avg * 0.92 + rms * 0.08;
        beat
    }
}

#[cfg(unix)]
mod imp {
    use super::Analyzer;
    use std::io::Read;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Arc;

    pub struct Music {
        child: Child,
        active: Arc<AtomicBool>,
        beats: Arc<AtomicU32>,
        alive: Arc<AtomicBool>,
    }

    impl Music {
        /// Start listening. None if `parec` isn't installed.
        pub fn start(sens: u32) -> Option<Music> {
            let mut cmd = Command::new("parec");
            cmd.args([
                "-d",
                "@DEFAULT_MONITOR@",
                "--format=s16le",
                "--rate=8000",
                "--channels=1",
                "--latency-msec=50",
                "--client-name=myhelpy",
                "--stream-name=music-level",
            ]);
            Music::spawn(cmd, sens)
        }

        /// Run `cmd`, which must write raw 8 kHz mono s16le audio to stdout.
        pub fn spawn(mut cmd: Command, sens: u32) -> Option<Music> {
            cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            let mut child = cmd.spawn().ok()?;
            let mut out = child.stdout.take()?;
            let active = Arc::new(AtomicBool::new(false));
            let beats = Arc::new(AtomicU32::new(0));
            let alive = Arc::new(AtomicBool::new(true));
            let (a, b, l) = (active.clone(), beats.clone(), alive.clone());
            std::thread::spawn(move || {
                let mut an = Analyzer::new(sens);
                let mut buf = [0u8; 800]; // 400 samples = 50 ms
                while out.read_exact(&mut buf).is_ok() {
                    let sum: f64 = buf
                        .chunks_exact(2)
                        .map(|c| {
                            let s = i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0;
                            s * s
                        })
                        .sum();
                    let rms = (sum / 400.0).sqrt() as f32;
                    if an.feed(rms, 0.05) {
                        b.fetch_add(1, Ordering::Relaxed);
                    }
                    a.store(an.active, Ordering::Relaxed);
                }
                l.store(false, Ordering::Relaxed);
            });
            Some(Music { child, active, beats, alive })
        }

        pub fn active(&self) -> bool {
            self.active.load(Ordering::Relaxed)
        }
        pub fn beats(&self) -> u32 {
            self.beats.load(Ordering::Relaxed)
        }
        pub fn alive(&self) -> bool {
            self.alive.load(Ordering::Relaxed)
        }
    }

    impl Drop for Music {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(not(unix))]
mod imp {
    pub struct Music;
    impl Music {
        pub fn start(_sens: u32) -> Option<Music> {
            None
        }
        pub fn active(&self) -> bool {
            false
        }
        pub fn beats(&self) -> u32 {
            0
        }
        pub fn alive(&self) -> bool {
            false
        }
    }
}

pub use imp::Music;

#[cfg(test)]
mod tests {
    use super::*;

    /// 50 ms windows: silence, then a steady "song" with a pulse every 0.5 s, then silence.
    #[test]
    fn detects_music_beats_and_silence() {
        let mut a = Analyzer::new(100);
        let mut beats = 0;
        // 2 s of silence: nothing
        for _ in 0..40 {
            assert!(!a.feed(0.0, 0.05));
        }
        assert!(!a.active);
        // 6 s of music
        for i in 0..120 {
            let pulse = i % 10 == 0;
            if a.feed(if pulse { 0.30 } else { 0.08 }, 0.05) {
                beats += 1;
            }
        }
        assert!(a.active, "should detect music");
        assert!(beats >= 6, "expected beats on the pulses, got {beats}");
        // 3 s of silence: stops
        for _ in 0..60 {
            a.feed(0.0, 0.05);
        }
        assert!(!a.active, "should stop after silence");
    }

    #[test]
    fn short_ding_is_not_music() {
        let mut a = Analyzer::new(100);
        for _ in 0..6 {
            a.feed(0.3, 0.05); // 0.3 s ding
        }
        for _ in 0..60 {
            a.feed(0.0, 0.05);
        }
        assert!(!a.active);
    }

    #[test]
    fn sensitivity_changes_threshold() {
        let quiet = 0.004;
        let mut normal = Analyzer::new(100);
        let mut high = Analyzer::new(300);
        for _ in 0..40 {
            normal.feed(quiet, 0.05);
            high.feed(quiet, 0.05);
        }
        assert!(!normal.active && high.active);
    }

    #[cfg(unix)]
    #[test]
    fn reads_a_stream_from_a_process() {
        use std::process::Command;
        // python writes 3 s of loud noise-ish audio at 8 kHz s16le, then exits
        let mut c = Command::new("python3");
        c.args(["-I", "-c", "import sys,struct,math\nfor n in range(8000*3):\n    sys.stdout.buffer.write(struct.pack('<h', int(12000*math.sin(n*0.3))))\nsys.stdout.flush()"]);
        let Some(m) = Music::spawn(c, 100) else { return };
        let mut ok = false;
        for _ in 0..100 {
            if m.active() {
                ok = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(ok, "never became active");
    }
}
