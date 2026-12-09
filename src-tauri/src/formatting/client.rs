//! The bundled llama.cpp server running the cleanup model: started on this PC only (127.0.0.1),
//! kept warm while smart formatting is on, stopped when dropped.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::Duration;

use crate::pipeline::Formatter;

/// A dictation waits at most this long for the model; after that the transcript is pasted.
pub const FORMAT_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long the server may take to load the model.
const START_TIMEOUT: Duration = Duration::from_secs(30);
/// Exactly the prompt the model was trained with.
pub const SYSTEM_PROMPT: &str =
    "Format this dictation. Add quotation marks, list layout and self-corrections where needed; otherwise return it unchanged.";

/// Where the bundled server lives, under the app's resource folder.
pub fn server_exe(resource_dir: &Path) -> PathBuf {
    resource_dir.join("llama").join("llama-server.exe")
}

/// The chat request: the trained system prompt, the dictation, greedy decoding, and room for the
/// answer (about the input's length plus list markers and quotes).
pub fn request_body(text: &str) -> serde_json::Value {
    let estimate = (text.chars().count() / 3 + 16) as u64;
    serde_json::json!({
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": text},
        ],
        "temperature": 0.0,
        "max_tokens": (estimate * 2).clamp(16, 512),
        "cache_prompt": true,
    })
}

/// The model's answer, without any empty thinking block, or None if there isn't one.
pub fn parse_reply(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let content = v["choices"][0]["message"]["content"].as_str()?;
    let answer = match (content.find("<think>"), content.find("</think>")) {
        (Some(a), Some(b)) if a < b => format!("{}{}", &content[..a], &content[b + "</think>".len()..]),
        _ => content.to_string(),
    };
    // An answer cut off at max_tokens is incomplete; don't use it.
    if v["choices"][0]["finish_reason"].as_str().is_some_and(|r| r != "stop") {
        return None;
    }
    let answer = answer.trim();
    (!answer.is_empty()).then(|| answer.to_string())
}

/// The server's command line. Slots (which can return the last prompt) and the web UI are off,
/// and every request needs this launch's random key, so other software on the PC can't read
/// dictations from it.
pub fn server_args(model: &Path, port: u16, key: &str) -> Vec<String> {
    let mut args: Vec<String> = vec!["-m".into(), model.to_string_lossy().into_owned()];
    for a in [
        "--host", "127.0.0.1", "--port", &port.to_string(), "--api-key", key, "--no-slots", "--no-webui", "--jinja",
        "--chat-template-kwargs", r#"{"enable_thinking":false}"#, "--temp", "0", "-c", "2048", "-np", "1",
    ] {
        args.push(a.to_string());
    }
    args
}

/// Localhost only: connecting should be instant, so a stopped server fails fast instead of
/// holding up a dictation.
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_millis(200)).build()
}

/// A random key for one launch (no extra dependency: OS-seeded hash of time and process id).
fn random_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i ^ std::process::id() as u64);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

pub struct CleanupServer {
    child: Child,
    port: u16,
    key: String,
    agent: ureq::Agent,
}

impl CleanupServer {
    /// Starts the server on a free local port and waits (up to 30 s) until the model is loaded.
    pub fn start(exe: &Path, model: &Path) -> anyhow::Result<Self> {
        use std::process::{Command, Stdio};
        let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let key = random_key();
        let mut cmd = Command::new(exe);
        cmd.args(server_args(model, port, &key)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd.spawn().map_err(|e| anyhow::anyhow!("couldn't start the formatting server: {e}"))?;
        end_with_utter(&child);
        let mut server = Self { child, port, key, agent: agent() };
        let started = std::time::Instant::now();
        loop {
            if let Some(status) = server.child.try_wait()? {
                anyhow::bail!("the formatting server stopped while loading ({status})");
            }
            let health = server.agent.get(&server.url("/health")).timeout(Duration::from_secs(2)).call();
            if matches!(health, Ok(r) if r.status() == 200) {
                return Ok(server);
            }
            anyhow::ensure!(started.elapsed() < START_TIMEOUT, "the formatting server didn't start in time");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// The server process has stopped (crashed or killed).
    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

impl Formatter for CleanupServer {
    fn format(&mut self, text: &str) -> Option<String> {
        if self.exited() {
            return None;
        }
        let reply = self
            .agent
            .post(&self.url("/v1/chat/completions"))
            .timeout(FORMAT_TIMEOUT)
            .set("Authorization", &format!("Bearer {}", self.key))
            .set("Content-Type", "application/json")
            .send_string(&request_body(text).to_string())
            .map_err(|e| matches!(e, ureq::Error::Transport(_)))
            .and_then(|r| r.into_string().map_err(|_| true));
        match reply {
            Ok(body) => parse_reply(&body),
            Err(transport) => {
                log::warn!("formatting: no answer from the model ({})", if transport { "timed out or not reachable" } else { "error status" });
                None
            }
        }
    }
}

/// Puts the server in a Windows job that's closed when Utter's process ends, however it ends
/// (even a crash), so the server never outlives Utter holding ~600 MB.
fn end_with_utter(child: &Child) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use std::sync::OnceLock;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        // One job for the whole app; its handle is never closed, so it goes when Utter does.
        static JOB: OnceLock<Option<isize>> = OnceLock::new();
        let job = JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .ok()?;
            Some(job.0 as isize)
        });
        let assigned = job.is_some_and(|job| unsafe {
            AssignProcessToJobObject(HANDLE(job as *mut core::ffi::c_void), HANDLE(child.as_raw_handle())).is_ok()
        });
        if !assigned {
            log::warn!("formatting: couldn't tie the server to Utter's lifetime; it's stopped on exit instead");
        }
    }
}

impl Drop for CleanupServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_has_system_prompt_and_greedy_settings() {
        let body = request_body("Type yes to confirm.");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], SYSTEM_PROMPT);
        assert_eq!(body["messages"][1]["role"], "user");
        assert_eq!(body["messages"][1]["content"], "Type yes to confirm.");
        assert_eq!(body["temperature"], 0.0);
        let max = body["max_tokens"].as_u64().unwrap();
        assert!((16..=512).contains(&max), "{max}");
    }

    #[test]
    fn parse_reply_reads_content_and_drops_think() {
        let json = r#"{"choices":[{"message":{"role":"assistant","content":"<think>\n\n</think>\n\nType \"yes\" to confirm."}}]}"#;
        assert_eq!(parse_reply(json).as_deref(), Some("Type \"yes\" to confirm."));
    }

    #[test]
    fn parse_reply_rejects_a_cut_off_answer() {
        let json = r#"{"choices":[{"finish_reason":"length","message":{"content":"1. Eggs\n2. Mi"}}]}"#;
        assert_eq!(parse_reply(json), None);
        let json = r#"{"choices":[{"finish_reason":"stop","message":{"content":"Done."}}]}"#;
        assert_eq!(parse_reply(json).as_deref(), Some("Done."));
    }

    #[test]
    fn server_args_turn_off_slots_and_webui_and_need_a_key() {
        let args = server_args(std::path::Path::new("m.gguf"), 1234, "k3y");
        for flag in ["--no-slots", "--no-webui", "--api-key"] {
            assert!(args.iter().any(|a| a == flag), "{flag}");
        }
        assert!(args.windows(2).any(|w| w[0] == "--host" && w[1] == "127.0.0.1"));
    }

    #[test]
    fn a_dead_server_answers_none_at_once() {
        let child = std::process::Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        let mut server = CleanupServer { child, port: 9, key: "k".into(), agent: agent() };
        std::thread::sleep(Duration::from_millis(300)); // let it exit
        let t = std::time::Instant::now();
        assert_eq!(server.format("Hello."), None);
        assert!(server.exited());
        assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
    }

    #[test]
    fn parse_reply_none_on_garbage() {
        assert_eq!(parse_reply("not json"), None);
        assert_eq!(parse_reply(r#"{"choices":[]}"#), None);
        assert_eq!(parse_reply(r#"{"choices":[{"message":{"content":"   "}}]}"#), None);
    }

    /// Needs the fetched binaries (scripts/fetch-llama.ps1) and UTTER_CLEANUP_MODEL.
    #[test]
    #[ignore]
    fn server_formats_a_sentence() {
        let model = std::env::var_os("UTTER_CLEANUP_MODEL").expect("set UTTER_CLEANUP_MODEL");
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join("llama").join("llama-server.exe");
        let mut server = CleanupServer::start(&exe, Path::new(&model)).unwrap();
        let out = server.format("It contains is, is not, contains, and starts with.").unwrap();
        assert_eq!(out, "It contains \"is\", \"is not\", \"contains\", and \"starts with\".");
    }
}
