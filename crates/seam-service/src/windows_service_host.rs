use std::{ffi::OsString, path::Path, time::Duration};

use clap::Parser;
use seam_core::{Instance, record_failure};
use tokio::sync::Notify;
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

use crate::{Arguments, registration::service_name, run_until};

const FAILED: u32 = 1;

define_windows_service!(service_entry, service_main);

pub fn run(instance: &Instance) -> anyhow::Result<()> {
    service_dispatcher::start(service_name(instance), service_entry)?;
    Ok(())
}

fn service_main(_: Vec<OsString>) {
    if let Err(error) = serve_until_stopped() {
        record(&error);
    }
}

fn serve_until_stopped() -> anyhow::Result<()> {
    let instance = Arguments::parse().instance;
    let stop = std::sync::Arc::new(Notify::new());
    let stopper = std::sync::Arc::clone(&stop);
    let handle =
        service_control_handler::register(service_name(&instance), move |control| match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                stopper.notify_one();
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        })?;

    let result = run_until(&instance, stop.notified(), || {
        let accepts = ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN;
        Ok(handle.set_service_status(status(ServiceState::Running, accepts, 0))?)
    });
    if let Err(error) = &result {
        record(error);
    }
    let code = if result.is_ok() { 0 } else { FAILED };
    let stopped = status(ServiceState::Stopped, ServiceControlAccept::empty(), code);
    handle.set_service_status(stopped)?;
    Ok(())
}

fn record(error: &anyhow::Error) {
    if let Some(folder) = std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(Path::parent)
    {
        record_failure(folder, &format!("{error:#}"));
    }
}

fn status(state: ServiceState, accepts: ServiceControlAccept, code: u32) -> ServiceStatus {
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: accepts,
        exit_code: if code == 0 {
            ServiceExitCode::Win32(0)
        } else {
            ServiceExitCode::ServiceSpecific(code)
        },
        checkpoint: 0,
        wait_hint: Duration::ZERO,
        process_id: None,
    }
}
