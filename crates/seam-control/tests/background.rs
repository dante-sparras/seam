#![allow(clippy::unwrap_used)]

use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::Arc,
    time::{Duration, Instant},
};

use seam_control::{BackgroundControl, CuaSettings};
use seam_core::{
    Act, Agent, ComputerId, Direction, ElementId, Field, Look, MouseButton, Seen, Spot, WindowId,
};
use serde_json::Value;

struct TestWindow {
    process: Child,
    report: PathBuf,
    title: String,
}

impl TestWindow {
    fn open(title: &str, folder: &Path, left: u32) -> Self {
        let title = format!("Seam test {title}");
        let report = folder.join(format!("{title}.json"));
        let script = root().join("scripts/test-window.ps1");
        let process = Command::new("pwsh")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-File"])
            .arg(script)
            .args(["-Title", &title, "-Report"])
            .arg(&report)
            .args(["-Left", &left.to_string(), "-Seconds", "40"])
            .spawn()
            .unwrap();
        let window = Self {
            process,
            report,
            title,
        };
        window.until(|state| state["handle"].is_i64());
        window
    }

    fn until(&self, holds: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let state = std::fs::read(&self.report)
                .ok()
                .and_then(|state| serde_json::from_slice(&state).ok())
                .unwrap_or(Value::Null);
            if holds(&state) {
                return state;
            }
            assert!(Instant::now() < deadline, "{} is {state}", self.title);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        let _ = self.process.kill();
    }
}

fn agent(name: &str) -> Agent {
    Agent {
        name: name.parse().unwrap(),
        computer: ComputerId::from_bytes([1; 32]),
        computer_name: "desktop".parse().unwrap(),
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Worker {
    control: Arc<BackgroundControl>,
    agent: Agent,
}

impl Worker {
    async fn see(&self, look: Look) -> Seen {
        self.control.look(&self.agent, look).await.unwrap()
    }

    async fn act(&self, act: Act) {
        self.control.act(&self.agent, act).await.unwrap();
    }

    async fn window(&self, title: &str) -> WindowId {
        let Seen::Windows(windows) = self.see(Look::Windows).await else {
            panic!("not windows");
        };
        windows
            .iter()
            .find(|window| window.title == title)
            .unwrap()
            .id
    }

    async fn tree(&self, window: WindowId) -> String {
        match self.see(Look::Elements { window, find: None }).await {
            Seen::Elements { tree, .. } => tree,
            other => panic!("{other:?}"),
        }
    }
}

fn element(tree: &str, text: &str) -> ElementId {
    let row = tree
        .lines()
        .find(|line| line.contains("- [s") && line.contains(&format!("\"{text}\"")))
        .unwrap_or_else(|| panic!("no {text} in {tree}"));
    let (_, rest) = row.split_once('[').unwrap();
    rest.split_once(']').unwrap().0.parse().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens windows on the screen, and needs scripts/fetch-cua-driver.ps1 -To target/debug/cua-driver"]
async fn two_agents_work_in_two_windows_at_once() {
    let folder = std::env::temp_dir().join(format!("seam-control-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let windows = [
        TestWindow::open("one", &folder, 60),
        TestWindow::open("two", &folder, 460),
    ];
    let control = Arc::new(BackgroundControl::new(CuaSettings {
        folder: root().join("target/debug/cua-driver"),
        home: folder.clone(),
        patience: Duration::from_secs(12),
    }));
    let worker = |name: &str| Worker {
        control: Arc::clone(&control),
        agent: agent(name),
    };
    let work = async |agent: Worker, test: &TestWindow| {
        let window = agent.window(&test.title).await;
        let text = format!("from {} åäö </text>", agent.agent);
        let tree = agent.tree(window).await;
        let note = element(&tree, "Note");
        let save = element(&tree, "Save");
        agent
            .act(Act::Type {
                into: Field::Element(note),
                text: text.clone(),
            })
            .await;
        agent
            .act(Act::Click {
                on: Spot::Element(save),
                button: MouseButton::Left,
                is_double: false,
            })
            .await;
        test.until(|state| state["clicks"] == 1 && state["text"] == text);
        agent
            .act(Act::Press {
                into: Field::Window(window),
                key: "f5".to_owned(),
            })
            .await;
        test.until(|state| state["key"] == "F5");
        agent
            .act(Act::Scroll {
                within: Field::Element(element(&tree, "Lines")),
                direction: Direction::Down,
                amount: 3,
            })
            .await;
        test.until(|state| state["firstLine"].as_i64() > Some(0));

        agent.tree(window).await;
        let reused = Act::Click {
            on: Spot::Element(element(&tree, "Save")),
            button: MouseButton::Left,
            is_double: false,
        };
        let refused = agent.control.act(&agent.agent, reused).await;
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("run `seam elements` again")
        );
    };

    tokio::join!(
        work(worker("Claude"), &windows[0]),
        work(worker("Codex"), &windows[1])
    );

    drop(windows);
    let _ = std::fs::remove_dir_all(folder);
}
