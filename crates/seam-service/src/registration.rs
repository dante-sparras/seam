use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use seam_ipc::Instance;
use windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
use windows_service::{
    service::{
        ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceStartType, ServiceState,
        ServiceType,
    },
    service_manager::{ServiceManager, ServiceManagerAccess},
};

use crate::{failure, program_files::program_files};

const PROGRAM: &str = "seam-service.exe";
const TIME_TO_CHANGE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(100);

pub fn service_name(instance: &Instance) -> String {
    format!("Seam-{instance}")
}

pub fn install(instance: &Instance) -> anyhow::Result<()> {
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .context("cannot change services. Run this as an administrator")?;
    let name = service_name(instance);
    if manager
        .open_service(&name, ServiceAccess::QUERY_STATUS)
        .is_ok()
    {
        bail!("{name} is already installed. Uninstall it first");
    }

    let folder = protected_folder(instance)?;
    let installed = copy_and_register(&manager, instance, &folder);
    if installed.is_err() {
        let _ = remove(&manager, instance, &folder);
    }
    installed
}

fn copy_and_register(
    manager: &ServiceManager,
    instance: &Instance,
    folder: &Path,
) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    let program = folder.join(PROGRAM);
    fs::copy(std::env::current_exe()?, &program)?;

    let info = ServiceInfo {
        name: OsString::from(service_name(instance)),
        display_name: OsString::from(format!("Seam ({instance})")),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: program,
        launch_arguments: ["run", "--instance", &instance.to_string()]
            .map(OsString::from)
            .to_vec(),
        dependencies: vec![],
        account_name: None,
        account_password: None,
    };
    let access = ServiceAccess::START | ServiceAccess::QUERY_STATUS;
    let service = manager.create_service(&info, access)?;
    service.start::<&str>(&[])?;
    wait_until(|| match service.query_status()?.current_state {
        ServiceState::Running => Ok(true),
        ServiceState::Stopped => bail!(
            "the service stopped while starting: {}",
            failure::recorded_in(folder)
        ),
        _ => Ok(false),
    })
}

pub fn uninstall(instance: &Instance) -> anyhow::Result<()> {
    let folder = protected_folder(instance)?;
    if std::env::current_exe()?.starts_with(&folder) {
        bail!("the installed copy cannot remove itself. Run another copy of {PROGRAM}");
    }
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    remove(&manager, instance, &folder)
}

fn remove(manager: &ServiceManager, instance: &Instance, folder: &Path) -> anyhow::Result<()> {
    let name = service_name(instance);
    let access = ServiceAccess::STOP | ServiceAccess::QUERY_STATUS | ServiceAccess::DELETE;
    match manager.open_service(&name, access) {
        Ok(service) => {
            if service.query_status()?.current_state != ServiceState::Stopped {
                service.stop()?;
                wait_until(|| Ok(service.query_status()?.current_state == ServiceState::Stopped))?;
            }
            service.delete()?;
        }
        Err(windows_service::Error::Winapi(error))
            if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST.0 as i32) => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot remove {name}. Run this as an administrator"));
        }
    }
    wait_until(|| match fs::remove_dir_all(folder) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(_) => Ok(false),
    })
    .with_context(|| format!("cannot remove {}", folder.display()))
}

fn protected_folder(instance: &Instance) -> anyhow::Result<PathBuf> {
    Ok(program_files()?.join("Seam").join(instance.to_string()))
}

fn wait_until(mut done: impl FnMut() -> anyhow::Result<bool>) -> anyhow::Result<()> {
    let deadline = Instant::now() + TIME_TO_CHANGE;
    while !done()? {
        if Instant::now() > deadline {
            bail!(
                "nothing changed within {} seconds",
                TIME_TO_CHANGE.as_secs()
            );
        }
        std::thread::sleep(PAUSE);
    }
    Ok(())
}
