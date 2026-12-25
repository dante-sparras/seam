use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc, Mutex as StdMutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use seam_core::replace_file;
use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Mutex, oneshot},
    time::timeout,
};

const PIN: &str = include_str!("../../../cua-driver.json");
const PROGRAM: &str = "cua-driver.exe";
const PROTOCOL: &str = "2025-06-18";
const IDLE: Duration = Duration::from_secs(5 * 60);
const NO_CONSOLE_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Error)]
pub enum CuaError {
    #[error("cua-driver could not be started from {0}: {1}")]
    NotStarted(PathBuf, io::Error),
    #[error("cua-driver is version {found}, but Seam needs {wanted}")]
    WrongVersion { found: String, wanted: String },
    #[error("cua-driver stopped or gave an answer that is not understood")]
    Stopped,
    #[error("it took too long, and was stopped")]
    TooSlow,
    #[error("the window does not take this in the background")]
    NotInTheBackground,
    #[error("that element id is out of date. To get new ones, run `seam elements` again")]
    OldElement,
    #[error("cua-driver said: {0}")]
    Refused(String),
}

#[derive(Deserialize)]
struct Pin {
    version: String,
}

#[derive(Deserialize)]
struct ToolResult {
    #[serde(default, rename = "isError")]
    is_error: bool,
    #[serde(default, rename = "structuredContent")]
    structured: Value,
    #[serde(default)]
    content: Vec<Value>,
}

#[derive(Clone)]
pub struct CuaSettings {
    pub folder: PathBuf,
    pub home: PathBuf,
    pub patience: Duration,
}

pub struct CuaDriver {
    settings: CuaSettings,
    running: Mutex<Option<Arc<Running>>>,
    last_call: StdMutex<Instant>,
}

type Waiting = Arc<StdMutex<Option<HashMap<u64, oneshot::Sender<Value>>>>>;

struct Running {
    child: StdMutex<Child>,
    input: Mutex<ChildStdin>,
    waiting: Waiting,
    next_id: AtomicU64,
}

impl CuaDriver {
    pub fn new(settings: CuaSettings) -> Self {
        Self {
            settings,
            running: Mutex::new(None),
            last_call: StdMutex::new(Instant::now()),
        }
    }

    pub fn is_idle(&self) -> bool {
        self.last_call
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
            > IDLE
    }

    pub async fn call(&self, tool: &str, arguments: Value) -> Result<Value, CuaError> {
        *self
            .last_call
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
        let call = async {
            let running = self.running().await?;
            running
                .request(
                    "tools/call",
                    json!({ "name": tool, "arguments": arguments }),
                )
                .await
        };
        let result = timeout(self.settings.patience, call)
            .await
            .map_err(|_| CuaError::TooSlow)??;
        let result: ToolResult = serde_json::from_value(result).map_err(|_| CuaError::Stopped)?;
        if !result.is_error {
            return Ok(result.structured);
        }
        if result.structured["code"] == "background_unavailable" {
            return Err(CuaError::NotInTheBackground);
        }
        if result.structured["refusal"]["code"] == "stale_element_token" {
            return Err(CuaError::OldElement);
        }
        let reason = result
            .content
            .iter()
            .find_map(|part| part["text"].as_str())
            .and_then(|text| text.lines().next())
            .unwrap_or("cua-driver gave no reason");
        Err(CuaError::Refused(reason.to_owned()))
    }

    async fn running(&self) -> Result<Arc<Running>, CuaError> {
        let mut running = self.running.lock().await;
        if let Some(running) = running.as_ref().filter(|running| running.is_alive()) {
            return Ok(Arc::clone(running));
        }
        let started = Arc::new(self.start().await?);
        *running = Some(Arc::clone(&started));
        Ok(started)
    }

    async fn start(&self) -> Result<Running, CuaError> {
        let program = self.settings.folder.join(PROGRAM);
        let not_started = |error| CuaError::NotStarted(program.clone(), error);
        self.write_settings().map_err(not_started)?;
        let mut child = Command::new(&program)
            .args(["mcp", "--legacy-mcp"])
            .env("HOME", &self.settings.home)
            .env("DO_NOT_TRACK", "1")
            .env("CUA_TELEMETRY_ENABLED", "false")
            .env("CUA_DRIVER_RS_UPDATE_CHECK", "0")
            .env_remove("CUA_DRIVER_DANGEROUSLY_BYPASS_APPROVALS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .creation_flags(NO_CONSOLE_WINDOW)
            .spawn()
            .map_err(not_started)?;
        let missing = || not_started(io::ErrorKind::BrokenPipe.into());
        let input = child.stdin.take().ok_or_else(missing)?;
        let output = child.stdout.take().ok_or_else(missing)?;
        let waiting: Waiting = Arc::new(StdMutex::new(Some(HashMap::new())));
        tokio::spawn(hand_out_answers(output, Arc::clone(&waiting)));

        let running = Running {
            child: StdMutex::new(child),
            input: Mutex::new(input),
            waiting,
            next_id: AtomicU64::new(1),
        };
        running.greet().await?;
        Ok(running)
    }

    fn write_settings(&self) -> io::Result<()> {
        let folder = self.settings.home.join(".cua-driver");
        std::fs::create_dir_all(&folder)?;
        let always_show_names = json!({ "cursor": { "badges": "verbose" } });
        replace_file(
            &folder.join("config.json"),
            always_show_names.to_string().as_bytes(),
        )
    }
}

struct StopUnlessAnswered<'a> {
    running: &'a Running,
    is_answered: bool,
}

impl Drop for StopUnlessAnswered<'_> {
    fn drop(&mut self) {
        if !self.is_answered {
            self.running.stop();
        }
    }
}

impl Running {
    async fn greet(&self) -> Result<(), CuaError> {
        let seam = json!({ "name": "seam", "version": env!("CARGO_PKG_VERSION") });
        let hello = json!({
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": seam,
        });
        let answer = self.request("initialize", hello).await?;
        let found = answer["serverInfo"]["version"]
            .as_str()
            .unwrap_or("unknown");
        let wanted = serde_json::from_str::<Pin>(PIN)
            .map_err(|_| CuaError::Stopped)?
            .version;
        if found != wanted {
            return Err(CuaError::WrongVersion {
                found: found.to_owned(),
                wanted,
            });
        }
        self.write(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await
    }

    fn is_alive(&self) -> bool {
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    fn stop(&self) {
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = child.start_kill();
    }

    async fn request(&self, method: &str, parameters: Value) -> Result<Value, CuaError> {
        let mut request = StopUnlessAnswered {
            running: self,
            is_answered: false,
        };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = oneshot::channel();
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or(CuaError::Stopped)?
            .insert(id, answer);
        let call = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": parameters });
        self.write(&call).await?;
        let mut answer = answered.await.map_err(|_| CuaError::Stopped)?;
        request.is_answered = true;
        if let Some(message) = answer["error"]["message"].as_str() {
            return Err(CuaError::Refused(message.to_owned()));
        }
        Ok(answer["result"].take())
    }

    async fn write(&self, message: &Value) -> Result<(), CuaError> {
        let line = format!("{message}\n");
        let mut input = self.input.lock().await;
        input
            .write_all(line.as_bytes())
            .await
            .map_err(|_| CuaError::Stopped)?;
        input.flush().await.map_err(|_| CuaError::Stopped)
    }
}

async fn hand_out_answers(output: ChildStdout, waiting: Waiting) {
    let mut lines = BufReader::new(output).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            break;
        };
        let answered = message["id"].as_u64().and_then(|id| {
            let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
            waiting.as_mut()?.remove(&id)
        });
        if let Some(answered) = answered {
            let _ = answered.send(message);
        }
    }
    waiting
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
}
