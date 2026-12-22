//! Read text from the clipboard by running a small system tool (no extra libraries).
//! Linux: `wl-paste` (package wl-clipboard), falling back to `xclip`. Windows: PowerShell.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Run a command and return its stdout if it succeeds within `secs` seconds.
pub fn run_timeout(mut cmd: Command, secs: u64) -> Option<Vec<u8>> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    // read on another thread so a big output can't fill the pipe and stall the program
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stdout.read_to_end(&mut v);
        v
    });
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = reader.join().ok()?;
                return status.success().then_some(out);
            }
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return None;
            }
        }
    }
}

fn read_raw() -> Option<Vec<u8>> {
    #[cfg(unix)]
    {
        let mut a = Command::new("wl-paste");
        a.arg("--no-newline");
        if let Some(out) = run_timeout(a, 2) {
            return Some(out);
        }
        let mut b = Command::new("xclip");
        b.args(["-selection", "clipboard", "-o"]);
        run_timeout(b, 2)
    }
    #[cfg(windows)]
    {
        let mut c = Command::new("powershell");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw",
        ]);
        run_timeout(c, 5)
    }
}

/// Clipboard text on one line (whitespace collapsed, at most 400 characters).
pub fn read_oneline() -> Option<String> {
    let raw = read_raw()?;
    let text = String::from_utf8_lossy(&raw);
    let line = text.trim_start_matches('\u{feff}').split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        None
    } else {
        Some(line.chars().take(400).collect())
    }
}
