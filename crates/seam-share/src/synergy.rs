#![allow(unsafe_code)]

use windows::Win32::{
    Foundation::CloseHandle,
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    },
};

const PROGRAMS_THAT_SHARE_THE_MOUSE: [(&str, &str); 8] = [
    ("synergy-core.exe", "Synergy"),
    ("synergys.exe", "Synergy"),
    ("synergyc.exe", "Synergy"),
    ("deskflow-core.exe", "Deskflow"),
    ("deskflow-server.exe", "Deskflow"),
    ("deskflow-client.exe", "Deskflow"),
    ("input-leaps.exe", "Input Leap"),
    ("input-leapc.exe", "Input Leap"),
];

pub fn program_that_shares_the_mouse() -> Option<&'static str> {
    let running = names_of_running_programs();
    PROGRAMS_THAT_SHARE_THE_MOUSE
        .into_iter()
        .find(|(program, _)| {
            running
                .iter()
                .any(|each| each.eq_ignore_ascii_case(program))
        })
        .map(|(_, name)| name)
}

fn names_of_running_programs() -> Vec<String> {
    let mut names = Vec::new();
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return names;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = unsafe { Process32FirstW(snapshot, &mut entry) };
    while found.is_ok() {
        let length = entry.szExeFile.iter().position(|unit| *unit == 0);
        let name = &entry.szExeFile[..length.unwrap_or(entry.szExeFile.len())];
        names.push(String::from_utf16_lossy(name));
        found = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    let _ = unsafe { CloseHandle(snapshot) };
    names
}
