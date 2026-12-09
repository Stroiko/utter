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
    let answer = answer.trim();
    (!answer.is_empty()).then(|| answer.to_string())
}

pub struct CleanupServer {
    child: Child,
    port: u16,
}

impl CleanupServer {
    /// Starts the server on a free local port and waits (up to 30 s) until the model is loaded.
    pub fn start(exe: &Path, model: &Path) -> anyhow::Result<Self> {
        use std::process::{Command, Stdio};
        let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut cmd = Command::new(exe);
        cmd.arg("-m").arg(model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--jinja", "--chat-template-kwargs", r#"{"enable_thinking":false}"#])
            .args(["--temp", "0", "-c", "2048", "-np", "1"])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd.spawn().map_err(|e| anyhow::anyhow!("couldn't start the formatting server: {e}"))?;
        end_with_utter(&child);
        let mut server = Self { child, port };
        let started = std::time::Instant::now();
        loop {
            if let Some(status) = server.child.try_wait()? {
                anyhow::bail!("the formatting server stopped while loading ({status})");
            }
            let health = ureq::get(&server.url("/health")).timeout(Duration::from_secs(2)).call();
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
}

impl Formatter for CleanupServer {
    fn format(&mut self, text: &str) -> Option<String> {
        let reply = ureq::post(&self.url("/v1/chat/completions"))
            .timeout(FORMAT_TIMEOUT)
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
