#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, sync::Arc, time::Duration};

use seam_control::{BackgroundControl, ControlError, CuaError, CuaSettings};
use seam_core::{Act, Agent, ComputerId, Effect, Field, MouseButton, Spot};
use tempfile::TempDir;
use tokio::time::sleep;

const PATIENCE: Duration = Duration::from_millis(600);
const LONGER_THAN_THE_SLOW_CALL: Duration = Duration::from_millis(1500);

struct StandIn {
    folder: TempDir,
    control: Arc<BackgroundControl>,
}

impl StandIn {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let test = std::env::current_exe().unwrap();
        let built = test.ancestors().nth(2).unwrap();
        let stand_in = built.join("examples/stand_in_cua_driver.exe");
        fs::copy(stand_in, folder.path().join("cua-driver.exe")).unwrap();
        let control = Arc::new(BackgroundControl::new(CuaSettings {
            folder: folder.path().to_owned(),
            home: folder.path().to_owned(),
            patience: PATIENCE,
        }));
        Self { folder, control }
    }

    async fn click_as(&self, name: &str) -> Result<Effect, ControlError> {
        let act = Act::Click {
            on: Spot::Element("s00000001:1".parse().unwrap()),
            button: MouseButton::Left,
            is_double: false,
        };
        self.control.act(&agent(name), act).await
    }

    fn done(&self) -> String {
        fs::read_to_string(self.folder.path().join("done.txt")).unwrap_or_default()
    }
}

fn agent(name: &str) -> Agent {
    Agent {
        name: name.parse().unwrap(),
        computer: ComputerId::from_bytes([1; 32]),
        computer_name: "desktop".parse().unwrap(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_that_took_too_long_never_happens_later() {
    let stand_in = StandIn::new();

    let slow = stand_in.click_as("Slow").await;
    sleep(LONGER_THAN_THE_SLOW_CALL).await;

    assert!(matches!(slow, Err(ControlError::Cua(CuaError::TooSlow))));
    assert_eq!(stand_in.done(), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_click_whose_caller_gave_up_never_happens_later() {
    let stand_in = StandIn::new();

    let gave_up = tokio::time::timeout(PATIENCE / 2, stand_in.click_as("Slow")).await;
    sleep(LONGER_THAN_THE_SLOW_CALL).await;

    assert!(gave_up.is_err());
    assert_eq!(stand_in.done(), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_agent_does_not_hold_up_another() {
    let stand_in = StandIn::new();

    let (slow, quick) = tokio::join!(stand_in.click_as("Slow"), stand_in.click_as("Quick"));

    assert!(slow.is_err());
    assert_eq!(quick.unwrap(), Effect::Confirmed);
    assert_eq!(stand_in.done(), "\"Quick on desktop\"\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_computer_cannot_start_programs_without_end() {
    let stand_in = StandIn::new();

    for number in 0..8 {
        stand_in.click_as(&format!("Agent {number}")).await.unwrap();
    }

    let ninth = stand_in.click_as("Agent 8").await;
    assert!(matches!(ninth, Err(ControlError::TooManyAgents)));
    assert!(stand_in.click_as("Agent 0").await.is_ok());
}

#[tokio::test]
async fn a_window_that_is_not_there_is_named() {
    let control = BackgroundControl::new(CuaSettings {
        folder: Path::new("C:/not/there").to_owned(),
        home: tempfile::tempdir().unwrap().path().to_owned(),
        patience: PATIENCE,
    });
    let act = Act::Press {
        into: Field::Window(0),
        key: "a".to_owned(),
    };

    let error = control.act(&agent("Claude"), act).await.unwrap_err();

    assert!(
        error.to_string().contains("there is no window 0"),
        "{error}"
    );
}
