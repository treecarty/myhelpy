//! Talk to a Gemini or Groq model. The HTTPS request is done by the `curl` program (installed on Arch,
//! and on Windows 10/11), so there is no TLS code in here. The API key goes to curl on stdin,
//! so it never shows up in the process list.

use std::io::Write;
use std::process::{Command, Stdio};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fontdue::Font;
use serde_json::{json, Value};

use crate::agent;
use crate::config::{self, Provider};


const SYSTEM_PROMPT: &str = "You are MyHelpy, a small friendly desktop pet that lives on the user's screen. \
Reply in plain text only: no markdown, no emoji, no lists. \
Keep answers short, one to three sentences, warm and a little playful.";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    User,
    Pet,
    /// something that happened (an action's result); shown dim, sent to the model as a note
    Note,
}

pub enum ChatEvent {
    Reply(String),
    Error(String),
}

pub struct Chat {
    pub history: Vec<(Role, String)>,
    pub busy: bool,
    /// last error or info line shown in the chat window
    pub notice: Option<String>,
    /// desktop control: the model's reply may contain an action
    pub agent: bool,
    /// an action waiting for the user's Allow
    pub pending: Option<agent::Act>,
    /// instructions for the model while desktop control is on
    pub prompt: String,
    /// he may take screenshots (so he needs a model that can see them)
    pub vision: bool,
    /// size of the last screenshot the model saw
    pub shot: Option<(u32, u32)>,
    /// an action that ran, waiting for the user to say whether it worked: (what, result)
    pub confirm: Option<(String, String)>,
    /// actions taken since the user last typed
    pub steps: u32,
    /// which service answers (set from the settings)
    pub provider: Provider,
    /// switch to another free model when one runs out of usage
    pub fallback: bool,
    model_used: String,
    /// models that hit a limit, and when to try them again
    cool: Arc<Mutex<HashMap<String, Instant>>>,
    rx: Option<Receiver<Result<(String, String), String>>>,
}

impl Chat {
    pub fn new() -> Chat {
        Chat {
            history: Vec::new(),
            busy: false,
            notice: None,
            agent: false,
            pending: None,
            prompt: String::new(),
            vision: false,
            shot: None,
            confirm: None,
            steps: 0,
            provider: Provider::Gemini,
            fallback: true,
            model_used: String::new(),
            cool: Arc::new(Mutex::new(HashMap::new())),
            rx: None,
        }
    }

    pub fn clear(&mut self) {
        self.history.clear();
        self.notice = None;
        self.pending = None;
        self.confirm = None;
        self.shot = None;
        self.steps = 0;
    }

    pub fn has_key(&self) -> bool {
        config::load_key(self.provider).is_some()
    }

    /// Save the key found on the clipboard.
    pub fn paste_key(&mut self) {
        match crate::clipboard::read_oneline() {
            None => self.notice = Some("Nothing to paste. Copy your key first (needs wl-clipboard on Linux).".into()),
            Some(k) if !config::valid_key(&k) => {
                self.notice = Some("That doesn't look like an API key. Copy only the key and try again.".into())
            }
            Some(k) => match config::save_key(self.provider, &k) {
                Ok(()) => self.notice = Some("Key saved. Say hi!".into()),
                Err(e) => self.notice = Some(format!("Couldn't save the key: {e}")),
            },
        }
    }

    pub fn forget_key(&mut self) {
        config::clear_key(self.provider);
        self.notice = Some(if config::key_from_env(self.provider) {
            "Saved key removed (the key is still set in your environment).".into()
        } else {
            "Key removed.".into()
        });
    }

    /// Start asking the model. The answer arrives later through `poll`.
    pub fn send(&mut self, text: &str, model: &str) -> Result<(), String> {
        if self.busy {
            return Err("Still thinking about the last one...".into());
        }
        self.steps = 0;
        self.pending = None;
        self.confirm = None;
        self.start((Role::User, text.to_string()), None, model)
    }

    /// Tell the model what happened (a result, a screenshot, the user's answer) and let it go on.
    pub fn follow_up(&mut self, note: &str, image: Option<String>) -> Result<(), String> {
        let model = self.model_used.clone();
        self.start((Role::Note, note.to_string()), image, &model)
    }

    fn start(&mut self, entry: (Role, String), image: Option<String>, model: &str) -> Result<(), String> {
        let Some(key) = config::load_key(self.provider) else {
            return Err("No API key yet. Click \"Paste key\" first.".into());
        };
        self.history.push(entry);
        self.history.truncate_front(40);
        self.notice = None;
        // while he can take screenshots, use a model that can look at them
        let model = if self.agent && self.vision && !self.provider.sees_images(model) {
            self.provider.vision_default()
        } else {
            model
        };
        self.model_used = model.to_string();

        let sys = if self.agent && !self.prompt.is_empty() { self.prompt.as_str() } else { SYSTEM_PROMPT };
        let mut msgs = vec![json!({"role": "system", "content": sys})];
        let start = self.history.len().saturating_sub(10);
        for (role, t) in &self.history[start..] {
            let r = if *role == Role::Pet { "assistant" } else { "user" };
            let t = if *role == Role::Note { format!("[result] {t}") } else { t.clone() };
            msgs.push(json!({"role": r, "content": t}));
        }
        let prov = self.provider;
        if let Some(img) = image {
            // the screenshot rides on the newest message only
            if let Some(last) = msgs.last_mut() {
                let text = last["content"].as_str().unwrap_or("").to_string();
                last["content"] = json!([
                    {"type": "text", "text": text},
                    {"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{img}")}}
                ]);
            }
        }
        let url = std::env::var("MYHELPY_API_URL").unwrap_or_else(|_| prov.url().to_string());
        let model = model.to_string();
        let tokens = if self.agent { 1500 } else { 800 };
        let (fallback, has_image) = (self.fallback, msgs.iter().any(|m| m["content"].is_array()));
        let cool = self.cool.clone();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(ask_chain(&url, &key, prov, &model, fallback, has_image, &msgs, tokens, &cool));
        });
        Ok(())
    }

    pub fn poll(&mut self) -> Option<ChatEvent> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(r) => {
                self.rx = None;
                self.busy = false;
                match r {
                    Ok((t, used)) => {
                        if used != self.model_used {
                            self.notice = Some(format!("Switched to {used}: {} ran out of usage for now.", self.model_used));
                        }
                        Some(ChatEvent::Reply(t))
                    }
                    Err(e) => {
                        self.notice = Some(e.clone());
                        Some(ChatEvent::Error(e))
                    }
                }
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
                let e = "The chat request stopped unexpectedly.".to_string();
                self.notice = Some(e.clone());
                Some(ChatEvent::Error(e))
            }
        }
    }
}

trait TruncateFront {
    fn truncate_front(&mut self, keep: usize);
}
impl<T> TruncateFront for Vec<T> {
    fn truncate_front(&mut self, keep: usize) {
        if self.len() > keep {
            self.drain(..self.len() - keep);
        }
    }
}

// ------------------------------------------------------------------ request

/// Escape a value for a double-quoted string in a curl config file.
fn curl_quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o
}

fn body(prov: Provider, model: &str, msgs: &[Value], reasoning: bool, tokens: u32) -> Value {
    let mut b = json!({
        "model": model,
        "messages": msgs,
        "temperature": 0.8,
    });
    match prov {
        Provider::Groq => {
            // reasoning models spend part of this on thinking, so leave room for the answer
            b["max_completion_tokens"] = json!(tokens);
            if reasoning && model.starts_with("openai/gpt-oss") {
                b["reasoning_effort"] = json!("low");
            } else if reasoning && model.starts_with("qwen/") {
                b["reasoning_effort"] = json!("none");
            }
        }
        Provider::Gemini => {
            if reasoning && model.starts_with("gemini-3") {
                b["reasoning_effort"] = json!("low");
            } else if reasoning && model.starts_with("gemini-2.5") {
                b["reasoning_effort"] = json!("none");
            }
        }
    }
    b
}

/// One HTTPS POST through curl. Returns (http status, response body).
fn post(prov: Provider, url: &str, key: &str, payload: &Value) -> Result<(u16, String), String> {
    let who = prov.name();
    if !config::valid_key(key) {
        return Err("The saved API key looks wrong. Paste it again.".into());
    }
    let cfg = format!(
        "url = \"{}\"\nrequest = \"POST\"\nheader = \"Authorization: Bearer {}\"\nheader = \"Content-Type: application/json\"\ndata-binary = \"{}\"\n",
        curl_quote(url),
        key,
        curl_quote(&payload.to_string())
    );
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "--max-time", "45", "-w", "\n%{http_code}", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|_| "curl isn't installed, and chat needs it.".to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| format!("curl failed: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_lowercase();
        return Err(if err.contains("resolve") || err.contains("connect") {
            format!("I can't reach {who}. Is your internet on?")
        } else if err.contains("timed out") {
            format!("{who} took too long to answer. Try again.")
        } else {
            format!("The request failed: {}", err.trim().chars().take(120).collect::<String>())
        });
    }
    let (body, code) = stdout.rsplit_once('\n').ok_or_else(|| format!("{who} sent an odd reply."))?;
    let code: u16 = code.trim().parse().map_err(|_| format!("{who} sent an odd reply."))?;
    Ok((code, body.to_string()))
}

fn api_error_text(body: &str) -> String {
    // Gemini sometimes wraps the error in a list: [{"error": {...}}]
    let v = serde_json::from_str::<Value>(body).unwrap_or(Value::Null);
    let e = if v.is_array() { &v[0]["error"] } else { &v["error"] };
    e["message"].as_str().map(String::from).unwrap_or_default()
}
fn interpret(prov: Provider, code: u16, resp: &str, model: &str) -> Result<String, String> {
    let who = prov.name();
    if code == 200 {
        let v: Value = serde_json::from_str(resp).map_err(|_| format!("{who} sent an odd reply."))?;
        let text = agent::strip_think(v["choices"][0]["message"]["content"].as_str().unwrap_or("")).trim().to_string();
        return if text.is_empty() { Err("I got an empty answer. Try asking again.".into()) } else { Ok(text) };
    }
    let msg = api_error_text(resp);
    let low = msg.to_lowercase();
    let no_model = || format!("The model \"{model}\" isn't available. Pick another with --model (see {}).", prov.models_page());
    Err(match code {
        401 | 403 => format!("{who} rejected the API key. Click \"Paste key\" and try again."),
        400 if low.contains("api key") => format!("{who} rejected the API key. Click \"Paste key\" and try again."),
        429 => format!("{who} says I'm talking too much (rate limit). Try again in a minute."),
        404 => no_model(),
        _ if low.contains("model") && (low.contains("decommission") || low.contains("not found") || low.contains("does not exist")) => no_model(),
        _ => format!("{who} error {code}: {}", msg.chars().take(140).collect::<String>()),
    })
}


/// How long to leave a model alone after this response, if it means "try another model".
fn switch_cooldown(code: u16, body: &str) -> Option<u64> {
    let low = api_error_text(body).to_lowercase();
    match code {
        429 if low.contains("per day") || low.contains("perday") || low.contains("quota exceeded") && low.contains("day") || low.contains("tpd") || low.contains("rpd") || low.contains("daily") => Some(3600),
        429 | 503 => Some(60),
        404 => Some(6 * 3600),
        _ if low.contains("model") && (low.contains("decommission") || low.contains("not found") || low.contains("does not exist")) => {
            Some(6 * 3600)
        }
        _ => None,
    }
}

/// Try the preferred model, then (if allowed) the other free ones. Returns (answer, model used).
#[allow(clippy::too_many_arguments)]
fn ask_chain(
    url: &str,
    key: &str,
    prov: Provider,
    preferred: &str,
    fallback: bool,
    has_image: bool,
    msgs: &[Value],
    tokens: u32,
    cool: &Mutex<HashMap<String, Instant>>,
) -> Result<(String, String), String> {
    let mut list = vec![preferred.to_string()];
    if fallback {
        for m in prov.chain() {
            // a screenshot can only go to a model that can see it
            if *m != preferred && (!has_image || prov.sees_images(m)) {
                list.push(m.to_string());
            }
        }
    }
    let now = Instant::now();
    let cooling = |m: &str| cool.lock().ok().and_then(|c| c.get(m).copied()).is_some_and(|t| t > now);
    let mut todo: Vec<String> = list.iter().filter(|m| !cooling(m)).cloned().collect();
    if todo.is_empty() {
        todo = list.clone(); // everything is cooling: try anyway, in order
    }
    let mut last = None;
    for m in &todo {
        let (r, cd) = ask_one(prov, url, key, m, msgs, tokens);
        match (r, cd) {
            (Ok(t), _) => return Ok((t, m.clone())),
            (Err(e), Some(secs)) => {
                if let Ok(mut c) = cool.lock() {
                    c.insert(m.clone(), Instant::now() + Duration::from_secs(secs));
                }
                last = Some(e);
            }
            (Err(e), None) => return Err(e),
        }
    }
    Err(if todo.len() > 1 {
        "Every free model is out of usage right now. Try again in a minute.".to_string()
    } else {
        last.unwrap_or_else(|| "No answer.".into())
    })
}

/// One model, one question. The second value says when the error means "use another model".
fn ask_one(prov: Provider, url: &str, key: &str, model: &str, msgs: &[Value], tokens: u32) -> (Result<String, String>, Option<u64>) {
    let r = (|| {
        let (mut code, mut resp) = post(prov, url, key, &body(prov, model, msgs, true, tokens))?;
        // if this model dislikes the reasoning setting, try once more without it
        if code == 400 && api_error_text(&resp).to_lowercase().contains("reasoning") {
            (code, resp) = post(prov, url, key, &body(prov, model, msgs, false, tokens))?;
        }
        Ok::<_, String>((code, resp))
    })();
    match r {
        Err(e) => (Err(e), None),
        Ok((code, resp)) => (interpret(prov, code, &resp, model), switch_cooldown(code, &resp)),
    }
}


// ------------------------------------------------------------------ text for bubbles

/// Drop markdown marks and characters the built-in font can't draw (emoji, etc).
fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0xFE00..=0xFE0F | 0x200D | 0x2B00..=0x2BFF)
}

pub fn clean(font: &Font, text: &str) -> String {
    let no_md = text.replace("**", "").replace('`', "").replace("__", "");
    let kept: String = no_md
        .chars()
        .filter(|&c| c.is_whitespace() || (c != '#' && c != '*' && !is_emoji(c) && font.lookup_glyph_index(c) != 0))
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cut a long answer into bubble-sized pieces, preferably at sentence ends.
pub fn split_bubbles(text: &str, max: usize) -> Vec<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // sentences
    let mut sentences: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        let end = matches!(c, '.' | '!' | '?' | '\u{2026}');
        if end && chars.get(i + 1).map_or(true, |n| *n == ' ') {
            sentences.push(std::mem::take(&mut cur).trim().to_string());
        }
    }
    if !cur.trim().is_empty() {
        sentences.push(cur.trim().to_string());
    }
    // break sentences that are too long on their own
    let mut parts: Vec<String> = Vec::new();
    for s in sentences {
        if s.chars().count() <= max {
            parts.push(s);
            continue;
        }
        let mut line = String::new();
        for w in s.split(' ') {
            let w_len = w.chars().count();
            if w_len > max {
                // one huge word: hard cut
                if !line.is_empty() {
                    parts.push(std::mem::take(&mut line));
                }
                let cs: Vec<char> = w.chars().collect();
                for piece in cs.chunks(max) {
                    parts.push(piece.iter().collect());
                }
                continue;
            }
            if !line.is_empty() && line.chars().count() + 1 + w_len > max {
                parts.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(w);
        }
        if !line.is_empty() {
            parts.push(line);
        }
    }
    // pack pieces together while they fit
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        match out.last_mut() {
            Some(last) if last.chars().count() + 1 + p.chars().count() <= max => {
                last.push(' ');
                last.push_str(&p);
            }
            _ => out.push(p),
        }
    }
    out
}

/// How long a bubble stays up, in seconds.
pub fn read_secs(text: &str) -> u64 {
    (2 + text.chars().count() as u64 / 14).clamp(3, 14)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpListener;

    #[test]
    fn splits_at_sentences_and_respects_max() {
        let t = "Hello there! I am a small bear. I like long walks on the taskbar, and I also enjoy sitting very still while you work on important things.";
        let v = split_bubbles(t, 60);
        assert!(v.len() >= 2, "{v:?}");
        assert!(v.iter().all(|s| s.chars().count() <= 60), "{v:?}");
        assert_eq!(v.join(" "), t); // nothing lost
        assert_eq!(split_bubbles("Short one.", 100), vec!["Short one."]);
        assert!(split_bubbles("   ", 100).is_empty());
    }

    #[test]
    fn splits_one_huge_word() {
        let v = split_bubbles(&"a".repeat(250), 100);
        assert_eq!(v.iter().map(|s| s.len()).collect::<Vec<_>>(), vec![100, 100, 50]);
    }

    #[test]
    fn quoting_for_curl_config() {
        assert_eq!(curl_quote("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }

    #[test]
    fn clean_removes_markdown_and_emoji() {
        let font = crate::ui::load_font();
        assert_eq!(clean(&font, "**Hi** there \u{1F600} friend"), "Hi there friend");
    }

    #[test]
    fn interprets_responses() {
        let ok = r#"{"choices":[{"message":{"role":"assistant","content":"  Hello!  ","reasoning":"..."}}]}"#;
        assert_eq!(interpret(Provider::Groq, 200, ok, "m").unwrap(), "Hello!");
        assert!(interpret(Provider::Groq, 200, r#"{"choices":[{"message":{"content":""}}]}"#, "m").unwrap_err().contains("empty"));
        let e401 = r#"{"error":{"message":"Invalid API Key","type":"invalid_request_error"}}"#;
        assert!(interpret(Provider::Groq, 401, e401, "m").unwrap_err().contains("rejected"));
        assert!(interpret(Provider::Groq, 429, "{}", "m").unwrap_err().contains("rate limit"));
        assert!(interpret(Provider::Groq, 404, "{}", "x/y").unwrap_err().contains("x/y"));
        let gone = r#"{"error":{"message":"The model `llama-3.1-8b-instant` has been decommissioned"}}"#;
        assert!(interpret(Provider::Groq, 400, gone, "llama").unwrap_err().contains("isn't available"));
        assert!(interpret(Provider::Groq, 500, "not json", "m").unwrap_err().contains("500"));
    }

    /// Full round trip through curl against a local mock server: checks the key is sent as a
    /// header, the body is valid JSON with our text (quotes, unicode), and the answer comes back.
    #[test]
    fn end_to_end_with_mock_server() {
        if Command::new("curl").arg("--version").output().is_err() {
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for round in 0..2 {
                let (mut sock, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(sock.try_clone().unwrap());
                let mut head = String::new();
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0u8; len];
                reader.read_exact(&mut body).unwrap();
                seen.push((head, String::from_utf8(body).unwrap()));
                let (code, payload) = if round == 0 {
                    (200, r#"{"choices":[{"message":{"content":"Hi **friend**! Nice to meet you."}}]}"#)
                } else {
                    (401, r#"{"error":{"message":"Invalid API Key"}}"#)
                };
                let resp = format!(
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                );
                sock.write_all(resp.as_bytes()).unwrap();
            }
            seen
        });

        let url = format!("http://127.0.0.1:{port}/openai/v1/chat/completions");
        let msgs = vec![json!({"role":"user","content":"say \"hi\" \\ caf\u{e9} \u{65e5}\u{672c}"})];
        let r = ask_one(Provider::Groq, &url, "gsk_test_key_1234567890", "openai/gpt-oss-20b", &msgs, 800).0;
        assert_eq!(r.unwrap(), "Hi **friend**! Nice to meet you.");
        let r2 = ask_one(Provider::Groq, &url, "gsk_test_key_1234567890", "openai/gpt-oss-20b", &msgs, 800).0;
        assert!(r2.unwrap_err().contains("rejected"));

        let seen = server.join().unwrap();
        let (head, body) = &seen[0];
        assert!(head.starts_with("POST /openai/v1/chat/completions"), "{head}");
        assert!(head.contains("Authorization: Bearer gsk_test_key_1234567890"), "{head}");
        let v: Value = serde_json::from_str(body).expect("request body is valid JSON");
        assert_eq!(v["model"], "openai/gpt-oss-20b");
        assert_eq!(v["reasoning_effort"], "low");
        assert_eq!(v["messages"][0]["content"], "say \"hi\" \\ caf\u{e9} \u{65e5}\u{672c}");
    }

    /// First model is rate limited, so the second one answers; the first is then skipped.
    #[test]
    fn switches_model_when_one_runs_out() {
        if Command::new("curl").arg("--version").output().is_err() {
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut models = Vec::new();
            for round in 0..3 {
                let (mut sock, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(sock.try_clone().unwrap());
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0u8; len];
                reader.read_exact(&mut body).unwrap();
                let v: Value = serde_json::from_slice(&body).unwrap();
                models.push(v["model"].as_str().unwrap().to_string());
                let (code, payload) = if round == 0 {
                    (429, r#"{"error":{"message":"Rate limit reached for model in organization on tokens per minute (TPM)"}}"#)
                } else {
                    (200, r#"{"choices":[{"message":{"content":"Hello from the backup."}}]}"#)
                };
                let resp = format!(
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                );
                sock.write_all(resp.as_bytes()).unwrap();
            }
            models
        });
        let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
        let msgs = vec![json!({"role":"user","content":"hi"})];
        let cool = Mutex::new(HashMap::new());
        let key = "gsk_test_key_1234567890";
        let r = ask_chain(&url, key, Provider::Groq, "openai/gpt-oss-120b", true, false, &msgs, 100, &cool).unwrap();
        assert_eq!(r, ("Hello from the backup.".to_string(), "qwen/qwen3.8-27b".to_string()));
        // the limited model is now skipped, so the next question goes straight to the backup
        let r = ask_chain(&url, key, Provider::Groq, "openai/gpt-oss-120b", true, false, &msgs, 100, &cool).unwrap();
        assert_eq!(r.1, "qwen/qwen3.8-27b");
        assert_eq!(server.join().unwrap(), ["openai/gpt-oss-120b", "qwen/qwen3.8-27b", "qwen/qwen3.8-27b"]);
    }

    #[test]
    fn gemini_bodies_and_errors() {
        let msgs = vec![json!({"role":"user","content":"hi"})];
        let b = body(Provider::Gemini, "gemini-3.5-flash-lite", &msgs, true, 800);
        assert_eq!(b["model"], "gemini-3.5-flash-lite");
        assert_eq!(b["reasoning_effort"], "low");
        assert!(b.get("max_completion_tokens").is_none());
        let b = body(Provider::Gemini, "gemini-3.5-flash-lite", &msgs, false, 800);
        assert!(b.get("reasoning_effort").is_none());
        // Gemini wraps some errors in a list
        let wrapped = r#"[{"error":{"code":400,"message":"API key not valid. Please pass a valid API key."}}]"#;
        let e = interpret(Provider::Gemini, 400, wrapped, "m").unwrap_err();
        assert!(e.contains("Gemini rejected the API key"), "{e}");
        assert!(interpret(Provider::Gemini, 429, "{}", "m").unwrap_err().contains("Gemini says"));
        assert!(interpret(Provider::Gemini, 404, "{}", "gemini-x").unwrap_err().contains("ai.google.dev"));
    }

    #[test]
    fn cooldown_rules() {
        assert_eq!(switch_cooldown(429, r#"{"error":{"message":"Rate limit reached ... per minute"}}"#), Some(60));
        assert_eq!(switch_cooldown(429, r#"{"error":{"message":"Rate limit reached ... tokens per day (TPD)"}}"#), Some(3600));
        assert_eq!(switch_cooldown(401, "{}"), None);
        assert_eq!(switch_cooldown(500, "{}"), None);
        assert!(switch_cooldown(400, r#"{"error":{"message":"The model `x` has been decommissioned"}}"#).is_some());
    }
}
