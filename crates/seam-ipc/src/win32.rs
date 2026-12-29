#![allow(unsafe_code)]

use std::{
    ffi::c_void, fmt, io, os::windows::io::AsRawHandle, os::windows::io::RawHandle, str::FromStr,
};

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
            },
            GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
            SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        Storage::FileSystem::{FILE_APPEND_DATA, FILE_GENERIC_READ, FILE_GENERIC_WRITE},
        System::{
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    },
    core::{HSTRING, PWSTR},
};

pub(crate) const TALK_WITHOUT_ADDING_LISTENERS: u32 =
    (FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0) & !FILE_APPEND_DATA.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account(String);

impl Account {
    pub fn system() -> Self {
        Self("S-1-5-18".to_owned())
    }

    pub fn is_system(&self) -> bool {
        *self == Self::system()
    }
}

impl FromStr for Account {
    type Err = io::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let is_plain = |unit: char| unit.is_ascii_digit() || unit == '-';
        match text.strip_prefix("S-1-") {
            Some(rest) if !rest.is_empty() && rest.chars().all(is_plain) => {
                Ok(Self(text.to_owned()))
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
}

impl fmt::Display for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

struct LocalMemory(*mut c_void);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn current_account() -> io::Result<Account> {
    account_of(unsafe { GetCurrentProcess() })
}

pub fn current_session() -> io::Result<u32> {
    let mut session = 0;
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }?;
    Ok(session)
}

pub fn account_of_process(process: u32) -> io::Result<Account> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }?;
    let process = OwnedHandle(process);
    account_of(process.0)
}

fn account_of(process: HANDLE) -> io::Result<Account> {
    let mut handle = HANDLE::default();
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut handle) }?;
    let token = OwnedHandle(handle);
    account_of_token(token.0.0)
}

pub fn account_of_token(token: RawHandle) -> io::Result<Account> {
    let token = HANDLE(token);

    let mut size = 0;
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut size) };
    let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut size,
        )
    }?;
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    account_from_sid(user.User.Sid)
}

fn account_from_sid(sid: PSID) -> io::Result<Account> {
    let mut text = PWSTR::null();
    unsafe { ConvertSidToStringSidW(sid, &mut text) }?;
    let _memory = LocalMemory(text.as_ptr().cast());
    let text = unsafe { text.to_string() }.map_err(io::Error::other)?;
    Ok(Account(text))
}

pub(crate) fn owner_of(pipe: &impl AsRawHandle) -> io::Result<Account> {
    let handle: RawHandle = pipe.as_raw_handle();
    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    unsafe {
        GetSecurityInfo(
            HANDLE(handle),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        )
    }
    .ok()?;
    let _memory = LocalMemory(descriptor.0);
    account_from_sid(owner)
}

fn rules_for(owner: &Account) -> String {
    let talk = TALK_WITHOUT_ADDING_LISTENERS;
    if owner.is_system() {
        format!("O:SYG:SYD:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;{talk:#x};;;IU)")
    } else {
        format!("O:{owner}G:{owner}D:P(A;;GA;;;SY)(A;;GA;;;{owner})")
    }
}

pub(crate) fn create_pipe(
    path: &str,
    owner: &Account,
    options: &ServerOptions,
) -> io::Result<NamedPipeServer> {
    create_pipe_with(path, &rules_for(owner), options)
}

pub(crate) fn create_pipe_for(
    path: &str,
    person: &Account,
    options: &ServerOptions,
) -> io::Result<NamedPipeServer> {
    let talk = TALK_WITHOUT_ADDING_LISTENERS;
    let rules = format!("O:SYG:SYD:P(A;;GA;;;SY)(A;;{talk:#x};;;{person})");
    create_pipe_with(path, &rules, options)
}

fn create_pipe_with(
    path: &str,
    rules: &str,
    options: &ServerOptions,
) -> io::Result<NamedPipeServer> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(rules),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }?;
    let _memory = LocalMemory(descriptor.0);
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    unsafe {
        options.create_with_security_attributes_raw(path, (&raw mut attributes).cast::<c_void>())
    }
}

pub(crate) fn connect(path: &str) -> io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    use std::os::windows::{fs::OpenOptionsExt, io::IntoRawHandle};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, SECURITY_IDENTIFICATION};

    let file = std::fs::OpenOptions::new()
        .access_mode(TALK_WITHOUT_ADDING_LISTENERS)
        .custom_flags(FILE_FLAG_OVERLAPPED.0)
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(path)?;
    unsafe {
        tokio::net::windows::named_pipe::NamedPipeClient::from_raw_handle(file.into_raw_handle())
    }
}
