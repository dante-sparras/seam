use std::{
    ffi::OsString,
    fs, io,
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use seam_ipc::Instance;
use windows_service::{
    service::{
        Service, ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceStartType, ServiceState,
        ServiceType,
    },
    service_manager::{ServiceManager, ServiceManagerAccess},
};

use crate::program_files::program_files;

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
    fs::create_dir_all(&folder)?;
    let program = folder.join(PROGRAM);
    fs::copy(std::env::current_exe()?, &program)?;

    let info = ServiceInfo {
        name: OsString::from(&name),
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
    wait_for(&service, ServiceState::Running)
}

pub fn uninstall(instance: &Instance) -> anyhow::Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let name = service_name(instance);
    let access = ServiceAccess::STOP | ServiceAccess::QUERY_STATUS | ServiceAccess::DELETE;
    let service = manager.open_service(&name, access).with_context(|| {
        format!("cannot remove {name}. It may not be installed, or this needs an administrator")
    })?;
    if service.query_status()?.current_state != ServiceState::Stopped {
        service.stop()?;
        wait_for(&service, ServiceState::Stopped)?;
    }
    service.delete()?;
    remove_when_unlocked(&protected_folder(instance)?)
}

fn protected_folder(instance: &Instance) -> anyhow::Result<PathBuf> {
    Ok(program_files()?.join("Seam").join(instance.to_string()))
}

fn wait_for(service: &Service, wanted: ServiceState) -> anyhow::Result<()> {
    let deadline = Instant::now() + TIME_TO_CHANGE;
    loop {
        let state = service.query_status()?.current_state;
        if state == wanted {
            return Ok(());
        }
        if Instant::now() > deadline {
            bail!("the service is {state:?} instead of {wanted:?}");
        }
        std::thread::sleep(PAUSE);
    }
}

fn remove_when_unlocked(folder: &PathBuf) -> anyhow::Result<()> {
    let deadline = Instant::now() + TIME_TO_CHANGE;
    loop {
        match fs::remove_dir_all(folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if Instant::now() > deadline => {
                return Err(error).with_context(|| format!("cannot remove {}", folder.display()));
            }
            Err(_) => std::thread::sleep(PAUSE),
            Ok(()) => return Ok(()),
        }
    }
}
