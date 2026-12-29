use std::{
    ffi::OsString,
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use seam_core::{
    Instance, PermissionStore, SERVICE_PROGRAM, folder_only_administrators_can_change,
    forget_failure, recorded_failure,
};
use windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
use windows_service::{
    service::{
        Service, ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceStartType, ServiceState,
        ServiceType,
    },
    service_manager::{ServiceManager, ServiceManagerAccess},
};

const NEXT_PROGRAM: &str = "seam-service.next.exe";
const PREVIOUS_PROGRAM: &str = "seam-service.previous.exe";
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

    let folder = folder_only_administrators_can_change(instance)?;
    let installed = copy_and_register(&manager, instance, &folder);
    if installed.is_err() {
        let _ = unregister(&manager, instance);
        let _ = remove_when_unlocked(|| fs::remove_file(folder.join(SERVICE_PROGRAM)));
        let _ = forget_failure(&folder);
        let _ = fs::remove_dir(&folder);
    }
    installed
}

fn copy_and_register(
    manager: &ServiceManager,
    instance: &Instance,
    folder: &Path,
) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    let program = folder.join(SERVICE_PROGRAM);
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
    start(&service, folder)
}

fn start(service: &Service, folder: &Path) -> anyhow::Result<()> {
    service.start::<&str>(&[])?;
    wait_until(|| match service.query_status()?.current_state {
        ServiceState::Running => Ok(true),
        ServiceState::Stopped => bail!(
            "the service stopped while starting: {}",
            recorded_failure(folder).unwrap_or_else(|| "it gave no reason".to_owned())
        ),
        _ => Ok(false),
    })
}

pub fn update(instance: &Instance) -> anyhow::Result<()> {
    let folder = folder_only_administrators_can_change(instance)?;
    if std::env::current_exe()?.starts_with(&folder) {
        bail!("the installed copy cannot replace itself. Run the new copy of {SERVICE_PROGRAM}");
    }
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let name = service_name(instance);
    let access = ServiceAccess::STOP | ServiceAccess::START | ServiceAccess::QUERY_STATUS;
    let service = manager.open_service(&name, access).with_context(|| {
        format!("cannot update {name}. Is it installed, and are you an administrator?")
    })?;
    let program = folder.join(SERVICE_PROGRAM);
    let (next, previous) = (folder.join(NEXT_PROGRAM), folder.join(PREVIOUS_PROGRAM));
    fs::copy(std::env::current_exe()?, &next)
        .with_context(|| format!("cannot write {}", next.display()))?;

    let swapped = stop(&service).and_then(|()| {
        remove_when_unlocked(|| fs::remove_file(&previous))?;
        wait_until(|| Ok(fs::rename(&program, &previous).is_ok()))?;
        fs::rename(&next, &program)?;
        start(&service, &folder)
    });
    if let Err(error) = swapped {
        if previous.exists() {
            let _ = stop(&service);
            let _ = wait_until(|| Ok(fs::rename(&previous, &program).is_ok()));
        }
        let is_back = start(&service, &folder).is_ok();
        let state = if is_back {
            "the previous one runs again"
        } else {
            "the previous one does not start either"
        };
        return Err(error).with_context(|| format!("{name} was not updated, and {state}"));
    }
    let _ = fs::remove_file(&previous);
    Ok(())
}

fn stop(service: &Service) -> anyhow::Result<()> {
    if service.query_status()?.current_state != ServiceState::Stopped {
        service.stop()?;
        wait_until(|| Ok(service.query_status()?.current_state == ServiceState::Stopped))?;
    }
    Ok(())
}

pub fn uninstall(instance: &Instance) -> anyhow::Result<()> {
    let folder = folder_only_administrators_can_change(instance)?;
    if std::env::current_exe()?.starts_with(&folder) {
        bail!("the installed copy cannot remove itself. Run another copy of {SERVICE_PROGRAM}");
    }
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    unregister(&manager, instance)?;
    PermissionStore::of(instance)
        .remove_all()
        .context("cannot remove the permissions. Run this as an administrator")?;
    remove_when_unlocked(|| fs::remove_dir_all(&folder))
        .with_context(|| format!("cannot remove {}", folder.display()))
}

fn unregister(manager: &ServiceManager, instance: &Instance) -> anyhow::Result<()> {
    let name = service_name(instance);
    let access = ServiceAccess::STOP | ServiceAccess::QUERY_STATUS | ServiceAccess::DELETE;
    match manager.open_service(&name, access) {
        Ok(service) => {
            stop(&service)?;
            service.delete()?;
        }
        Err(windows_service::Error::Winapi(error))
            if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST.0 as i32) => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot remove {name}. Run this as an administrator"));
        }
    }
    Ok(())
}

fn remove_when_unlocked(remove: impl Fn() -> io::Result<()>) -> anyhow::Result<()> {
    wait_until(|| match remove() {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(_) => Ok(false),
    })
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
