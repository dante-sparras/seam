#![allow(clippy::unwrap_used)]

use std::{io::Write, time::Duration};

use seam_ipc::{
    AskError, BindError, Endpoint, Instance, InvalidInstance, Listener, Reply, Request, Status,
    ask, current_account,
};
use tokio::net::windows::named_pipe::ServerOptions;

fn instance(test: &str) -> Instance {
    format!("{test}-{}", std::process::id()).parse().unwrap()
}

fn status() -> Status {
    Status {
        version: "1.2.3".to_owned(),
        pid: 42,
    }
}

fn start(endpoint: &Endpoint) {
    let listener = Listener::bind(endpoint).unwrap();
    tokio::spawn(listener.serve(|_| Reply::Status(status())));
}

fn pipe_path(instance: &Instance) -> String {
    format!(r"\\.\pipe\seam.{instance}.service")
}

#[tokio::test]
async fn a_running_program_answers_as_the_account_that_runs_it() {
    let endpoint = Endpoint::service(&instance("answers"));
    start(&endpoint);

    let answer = ask(&endpoint, &Request::Status).await.unwrap();

    assert_eq!(answer.reply, Reply::Status(status()));
    assert_eq!(answer.from, current_account().unwrap());
}

#[tokio::test]
async fn a_program_that_is_not_there_is_not_running() {
    let endpoint = Endpoint::service(&instance("absent"));

    let error = ask(&endpoint, &Request::Status).await.unwrap_err();

    assert!(matches!(error, AskError::NotRunning), "{error:?}");
}

#[tokio::test]
async fn a_second_copy_of_the_same_instance_is_refused() {
    let endpoint = Endpoint::service(&instance("second"));
    start(&endpoint);

    let second = Listener::bind(&endpoint);

    assert!(matches!(second, Err(BindError::AlreadyRunning)));
}

#[tokio::test]
async fn nonsense_and_silence_do_not_stop_later_answers() {
    let instance = instance("nonsense");
    let endpoint = Endpoint::service(&instance);
    start(&endpoint);
    let open = || {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_path(&instance))
    };

    open().unwrap().write_all(b"not json\n").unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let _silent = open().unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert!(ask(&endpoint, &Request::Status).await.is_ok());
}

#[tokio::test]
async fn many_callers_at_once_are_all_answered() {
    let endpoint = Endpoint::service(&instance("many"));
    start(&endpoint);

    let callers: Vec<_> = (0..100)
        .map(|_| {
            let endpoint = endpoint.clone();
            tokio::spawn(async move { ask(&endpoint, &Request::Status).await.is_ok() })
        })
        .collect();

    for caller in callers {
        assert!(caller.await.unwrap());
    }
}

#[test]
fn an_instance_name_cannot_reach_outside_its_own_folder_or_pipe() {
    for name in ["", "..", r"a\b", "a/b", "a.b", "A", "a b", &"a".repeat(33)] {
        assert_eq!(name.parse::<Instance>(), Err(InvalidInstance), "{name:?}");
    }
    assert_eq!("test-2".parse::<Instance>().unwrap().to_string(), "test-2");
}

#[tokio::test]
async fn a_program_that_never_answers_is_not_mistaken_for_one_that_is_not_running() {
    let instance = instance("mute");
    let _mute = ServerOptions::new().create(pipe_path(&instance)).unwrap();

    let error = ask(&Endpoint::service(&instance), &Request::Status)
        .await
        .unwrap_err();

    assert!(matches!(error, AskError::TimedOut), "{error:?}");
}
