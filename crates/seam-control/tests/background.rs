#![allow(clippy::unwrap_used)]

use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};

use seam_control::BackgroundControl;
use seam_core::{
    Act, AgentName, ComputerName, Direction, ElementId, Field, Look, MouseButton, Seen, Spot,
    WindowId,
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

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Agent {
    control: std::sync::Arc<BackgroundControl>,
    name: AgentName,
    from: ComputerName,
}

impl Agent {
    async fn see(&self, look: Look) -> Seen {
        self.control
            .look(&self.name, &self.from, look)
            .await
            .unwrap()
    }

    async fn act(&self, act: Act) {
        self.control.act(&self.name, &self.from, act).await.unwrap();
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
    let program = root().join("target/debug/seam-app.exe");
    let control = std::sync::Arc::new(BackgroundControl::beside(program));
    let agent = |name: &str| Agent {
        control: std::sync::Arc::clone(&control),
        name: name.parse().unwrap(),
        from: "desktop".parse().unwrap(),
    };
    let work = async |agent: Agent, test: &TestWindow| {
        let window = agent.window(&test.title).await;
        let text = format!("from {} åäö </text>", agent.name);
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
        let state = test.until(|state| state["clicks"] == 1 && state["text"] == text);
        let place = |name: &str| u32::try_from(state[name].as_i64().unwrap()).unwrap();
        agent
            .act(Act::Click {
                on: Spot::Position {
                    monitor: 1,
                    x: place("saveX"),
                    y: place("saveY"),
                },
                button: MouseButton::Left,
                is_double: false,
            })
            .await;
        test.until(|state| state["clicks"] == 2);
        agent
            .act(Act::Scroll {
                window,
                direction: Direction::Down,
                amount: 3,
            })
            .await;
        agent
            .act(Act::Press {
                window,
                key: "tab".to_owned(),
            })
            .await;

        agent.tree(window).await;
        let reused = Act::Click {
            on: Spot::Element(element(&tree, "Save")),
            button: MouseButton::Left,
            is_double: false,
        };
        let refused = agent.control.act(&agent.name, &agent.from, reused).await;
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("run `seam elements` again")
        );
    };

    tokio::join!(
        work(agent("Claude"), &windows[0]),
        work(agent("Codex"), &windows[1])
    );

    drop(windows);
    let _ = std::fs::remove_dir_all(folder);
}
