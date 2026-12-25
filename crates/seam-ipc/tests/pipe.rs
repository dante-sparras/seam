#![allow(clippy::unwrap_used)]

use std::{
    io::Write,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use seam_core::Instance;
use seam_ipc::{
    AskError, BindError, Endpoint, Listener, Service, ServiceReply, ServiceRequest, Status, ask,
    current_account,
};

fn instance(test: &str) -> Instance {
    format!("{test}-{}", std::process::id()).parse().unwrap()
}

fn status() -> Status {
    Status {
        version: "1.2.3".to_owned(),
        pid: 42,
    }
}

fn start(endpoint: &Endpoint<Service>) {
    let listener = Listener::bind(endpoint).unwrap();
    tokio::spawn(listener.serve(|_| std::future::ready(ServiceReply::Status(status()).into())));
}

fn pipe_path(instance: &Instance) -> String {
    format!(r"\\.\pipe\seam.{instance}.service")
}

#[tokio::test]
async fn a_running_program_answers_as_the_account_that_runs_it() {
    let endpoint = Endpoint::service(&instance("answers"));
    start(&endpoint);

    let answer = ask(&endpoint, &ServiceRequest::Status).await.unwrap();

    assert_eq!(answer.reply, ServiceReply::Status(status()));
    assert_eq!(answer.from, current_account().unwrap());
}

#[tokio::test]
async fn a_program_that_is_not_there_is_not_running() {
    let endpoint = Endpoint::service(&instance("absent"));

    let error = ask(&endpoint, &ServiceRequest::Status).await.unwrap_err();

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

    assert!(ask(&endpoint, &ServiceRequest::Status).await.is_ok());
}

#[tokio::test]
async fn many_callers_at_once_are_all_answered() {
    let endpoint = Endpoint::service(&instance("many"));
    start(&endpoint);

    let callers: Vec<_> = (0..100)
        .map(|_| {
            let endpoint = endpoint.clone();
            tokio::spawn(async move { ask(&endpoint, &ServiceRequest::Status).await.is_ok() })
        })
        .collect();

    for caller in callers {
        assert!(caller.await.unwrap());
    }
}

#[tokio::test]
async fn a_program_that_never_answers_is_not_mistaken_for_one_that_is_not_running() {
    let endpoint = Endpoint::service(&instance("mute"));
    let _mute = Listener::bind(&endpoint).unwrap();

    let error = ask(&endpoint, &ServiceRequest::Status).await.unwrap_err();

    assert!(matches!(error, AskError::TimedOut), "{error:?}");
}

#[tokio::test]
async fn callers_that_gave_up_do_not_keep_others_waiting() {
    let endpoint = Endpoint::service(&instance("gave-up"));
    let listener = Listener::bind(&endpoint).unwrap();
    let calls = AtomicUsize::new(0);
    tokio::spawn(listener.serve(move |_| {
        let is_early = calls.fetch_add(1, Ordering::Relaxed) < 40;
        async move {
            if is_early {
                std::future::pending::<()>().await;
            }
            ServiceReply::Status(status()).into()
        }
    }));

    for _ in 0..40 {
        let request = ask(&endpoint, &ServiceRequest::Status);
        let gave_up = tokio::time::timeout(Duration::from_millis(20), request).await;
        assert!(gave_up.is_err());
    }

    assert!(ask(&endpoint, &ServiceRequest::Status).await.is_ok());
}
