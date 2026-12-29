#![allow(unsafe_code)]

use std::{
    collections::{HashMap, hash_map::Entry},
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
            DuplicateTokenEx, SECURITY_ATTRIBUTES, SecurityImpersonation, SetTokenInformation,
            TOKEN_ALL_ACCESS, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary,
            TokenSessionId,
        },
        System::{
            RemoteDesktop::WTSQueryUserToken,
            Threading::{
                CREATE_NO_WINDOW, CreateEventW, CreateProcessAsUserW, GetCurrentProcess, INFINITE,
                OpenProcessToken, PROCESS_INFORMATION, STARTUPINFOW, SetEvent, TerminateProcess,
                WaitForSingleObject,
            },
        },
    },
    core::{HSTRING, PWSTR},
};

const TIME_TO_LET_GO: u32 = 1_000;

struct Owned(HANDLE);

unsafe impl Send for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Lent {
    process: Owned,
    ending: Owned,
}

pub struct Lender {
    instance: Instance,
    lent: Mutex<HashMap<u32, Lent>>,
}

impl Lender {
    pub fn new(instance: &Instance) -> Self {
        Self {
            instance: instance.clone(),
            lent: Mutex::default(),
        }
    }

    pub fn lend(&self, session: u32) -> Result<String, String> {
        let mut lent = self.lent.lock().unwrap_or_else(PoisonError::into_inner);
        lent.retain(|_, lent| lent.is_running());
        if let Entry::Vacant(free) = lent.entry(session) {
            let started = start(&self.instance, session).map_err(|error| error.to_string())?;
            free.insert(started);
        }
        Ok(hands_path(&self.instance, session))
    }
}

pub fn wait_for_the_end(ending: isize) {
    let ending = HANDLE(ending as *mut c_void);
    unsafe { WaitForSingleObject(ending, INFINITE) };
}

impl Lent {
    fn is_running(&self) -> bool {
        let waited = unsafe { WaitForSingleObject(self.process.0, 0) };
        waited == WAIT_TIMEOUT
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.ending.0) };
        let waited = unsafe { WaitForSingleObject(self.process.0, TIME_TO_LET_GO) };
        if waited == WAIT_TIMEOUT {
            let _ = unsafe { TerminateProcess(self.process.0, 0) };
        }
    }
}

fn start(instance: &Instance, session: u32) -> io::Result<Lent> {
    let mut person = HANDLE::default();
    unsafe { WTSQueryUserToken(session, &mut person) }?;
    let person = Owned(person);
    let person = account_of_token(person.0.0)?;

    let inherited = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        bInheritHandle: true.into(),
        ..Default::default()
    };
    let ending = unsafe { CreateEventW(Some(&inherited), true, false, None) }?;
    let ending = Owned(ending);
    let program = std::env::current_exe()?;
    let line = format!(
        "\"{}\" hands --instance {instance} --session {session} --person {person} \
         --ending {}",
        program.display(),
        ending.0.0 as isize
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
            true,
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
        ending,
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
