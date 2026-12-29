#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    io,
    os::windows::ffi::OsStrExt,
    sync::{Mutex, PoisonError},
};

use seam_core::Instance;
use seam_ipc::{account_of_token, hands_path};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT},
        Security::{
            DuplicateTokenEx, SecurityImpersonation, SetTokenInformation, TOKEN_ALL_ACCESS,
            TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary, TokenSessionId,
        },
        System::{
            RemoteDesktop::{WTSGetActiveConsoleSessionId, WTSQueryUserToken},
            Threading::{
                CREATE_NO_WINDOW, CreateProcessAsUserW, GetCurrentProcess, OpenProcessToken,
                PROCESS_INFORMATION, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::{HSTRING, PWSTR},
};

const NO_SESSION: u32 = u32::MAX;

struct Owned(HANDLE);

unsafe impl Send for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Lent {
    process: Owned,
    session: u32,
}

pub struct Lender {
    instance: Instance,
    lent: Mutex<Option<Lent>>,
}

impl Lender {
    pub fn new(instance: &Instance) -> Self {
        Self {
            instance: instance.clone(),
            lent: Mutex::default(),
        }
    }

    pub fn lend(&self) -> Result<String, String> {
        let session = unsafe { WTSGetActiveConsoleSessionId() };
        if session == NO_SESSION {
            return Err("nobody is at this computer".to_owned());
        }
        let mut lent = self.lent.lock().unwrap_or_else(PoisonError::into_inner);
        let is_running = lent
            .as_ref()
            .is_some_and(|lent| lent.session == session && lent.is_running());
        if !is_running {
            drop(lent.take());
            let started = start(&self.instance, session).map_err(|error| error.to_string())?;
            *lent = Some(started);
        }
        Ok(hands_path(&self.instance, session))
    }
}

impl Lent {
    fn is_running(&self) -> bool {
        let waited = unsafe { WaitForSingleObject(self.process.0, 0) };
        waited == WAIT_TIMEOUT
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let _ = unsafe { TerminateProcess(self.process.0, 0) };
    }
}

fn start(instance: &Instance, session: u32) -> io::Result<Lent> {
    let mut person = HANDLE::default();
    unsafe { WTSQueryUserToken(session, &mut person) }?;
    let person = Owned(person);
    let person = account_of_token(person.0.0)?;

    let program = std::env::current_exe()?;
    let line = format!(
        "\"{}\" hands --instance {instance} --session {session} --person {person}",
        program.display()
    );
    let mut line: Vec<u16> = std::ffi::OsStr::new(&line)
        .encode_wide()
        .chain([0])
        .collect();
    let token = own_token_in(session)?;
    let mut desktop: Vec<u16> = r"winsta0\default".encode_utf16().chain([0]).collect();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessAsUserW(
            Some(token.0),
            &HSTRING::from(program.as_path()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            None,
            &startup,
            &mut started,
        )
    }?;
    drop(Owned(started.hThread));
    Ok(Lent {
        process: Owned(started.hProcess),
        session,
    })
}

fn own_token_in(session: u32) -> io::Result<Owned> {
    let mut own = HANDLE::default();
    let access = TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY;
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut own) }?;
    let own = Owned(own);
    let mut copy = HANDLE::default();
    unsafe {
        DuplicateTokenEx(
            own.0,
            TOKEN_ALL_ACCESS,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut copy,
        )
    }?;
    let copy = Owned(copy);
    unsafe {
        SetTokenInformation(
            copy.0,
            TokenSessionId,
            (&raw const session).cast::<c_void>(),
            size_of::<u32>() as u32,
        )
    }?;
    Ok(copy)
}
