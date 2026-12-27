//! Per-session microphone controls and a bounded, typed WhatsApp reply.
use crate::{Action, Handle, Response, integrity, skydive};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0},
        Storage::FileSystem::*,
        System::{Com::CoCreateGuid, Pipes::*, Threading::*, WinRT::*},
        UI::{
            Shell::*,
            WindowsAndMessaging::{AllowSetForegroundWindow, SW_HIDE},
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};
const LOST: &str = "A conexão com o auxiliar foi encerrada. Autorize o acesso novamente.";
fn pipe_name(pid: u32, id: &str) -> Result<String> {
    ensure!(
        pid != 0 && id.len() == 32 && id.bytes().all(|ch| ch.is_ascii_hexdigit()),
        "Sessão inválida."
    );
    Ok(format!(r"\\.\pipe\sky-jarvis-{pid}-{id}"))
}
fn raw(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}
fn pending(file: &File) -> Result<bool> {
    let mut count = 0;
    unsafe {
        PeekNamedPipe(raw(file), None, 0, None, Some(&mut count), None)?;
    }
    Ok(count > 0)
}
fn connected_to_panel(file: &File, pid: u32) -> Result<bool> {
    let mut peer = 0;
    let mut path = [0u16; 1024];
    let mut n = path.len() as u32;
    unsafe {
        GetNamedPipeServerProcessId(raw(file), &mut peer)?;
        ensure!(peer == pid);
        let handle = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, peer)?);
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut n,
        )?;
    }
    let panel = PathBuf::from(String::from_utf16(&path[..n as usize])?);
    Ok(panel.parent() == std::env::current_exe()?.parent()
        && panel.file_name().is_some_and(|name| {
            name.eq_ignore_ascii_case("Sky Jarvis.exe")
                || name.eq_ignore_ascii_case("sky-jarvis.exe")
        }))
}

pub(super) struct Channel {
    pipe: File,
    helper: u32,
}
impl Channel {
    pub fn request() -> Result<(Self, Response)> {
        let exe = std::env::current_exe()?.with_file_name("sky-jarvis-access.exe");
        ensure!(
            exe.is_file(),
            "Auxiliar ausente. Extraia a pasta completa do Sky Jarvis."
        );
        let pid = std::process::id();
        let nonce = format!("{:032x}", unsafe { CoCreateGuid()? }.to_u128());
        let name = HSTRING::from(pipe_name(pid, &nonce)?);
        let pipe = unsafe {
            let handle = CreateNamedPipeW(
                &name,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                2048,
                2048,
                0,
                None,
            );
            ensure!(
                !handle.is_invalid(),
                "Não consegui preparar a conexão local."
            );
            File::from_raw_handle(handle.0)
        };
        let file = HSTRING::from(exe.as_os_str());
        let args = HSTRING::from(format!("{pid} {nonce}"));
        let dir = HSTRING::from(exe.parent().unwrap().as_os_str());
        let mut request = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            lpDirectory: PCWSTR(dir.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        // The only elevation path. ShellExecuteEx shows the normal Windows consent UI.
        if let Err(error) = unsafe { ShellExecuteExW(&mut request) } {
            if error.code() == ERROR_CANCELLED.to_hresult() {
                bail!("Autorização cancelada. Você pode continuar usando o treino e o teste local.")
            }
            bail!("O Windows não abriu o auxiliar. Confira se ele está na pasta do aplicativo.")
        }
        let process = Handle(request.hProcess);
        let helper = unsafe { GetProcessId(process.0) };
        ensure!(helper > 0, LOST);
        let start = Instant::now();
        loop {
            let mut client = 0;
            unsafe {
                let _ = ConnectNamedPipe(raw(&pipe), None);
                if GetNamedPipeClientProcessId(raw(&pipe), &mut client).is_ok() && client != 0 {
                    ensure!(
                        client == helper,
                        "O processo conectado não é o auxiliar autorizado."
                    );
                    break;
                }
                ensure!(WaitForSingleObject(process.0, 0) != WAIT_OBJECT_0, LOST);
            }
            ensure!(start.elapsed() < Duration::from_secs(8), LOST);
            thread::sleep(Duration::from_millis(35));
        }
        let mut this = Self { pipe, helper };
        let result = this.receive(|| true)?;
        Ok((this, result))
    }
    pub fn alive(&self) -> bool {
        pending(&self.pipe).is_ok()
    }
    fn receive(&mut self, active: impl Fn() -> bool) -> Result<Response> {
        let start = Instant::now();
        while !pending(&self.pipe).context(LOST)? {
            ensure!(active(), "Ação cancelada.");
            ensure!(
                start.elapsed() < Duration::from_secs(9),
                "O auxiliar não respondeu. Tente novamente."
            );
            thread::sleep(Duration::from_millis(25));
        }
        let mut result = [0];
        self.pipe.read_exact(&mut result).context(LOST)?;
        Response::from_byte(result[0])
    }
    pub fn reply(&mut self, reply: &crate::Reply, active: impl Fn() -> bool) -> Result<Response> {
        unsafe {
            let _ = AllowSetForegroundWindow(self.helper);
        }
        ensure!(active(), "Confirmação vencida.");
        self.pipe.write_all(&reply.encode()).context(LOST)?;
        self.receive(active)
    }
    pub fn send(&mut self, action: Action, active: impl Fn() -> bool) -> Result<Response> {
        if action == Action::Wake {
            unsafe {
                let _ = AllowSetForegroundWindow(self.helper);
            }
        }
        self.pipe.write_all(&[action as u8]).context(LOST)?;
        self.receive(active)
    }
}

fn decode(code: u8) -> Result<Action> {
    match code {
        1 => Ok(Action::Wake),
        2 => Ok(Action::Mute),
        _ => bail!("Ação inválida."),
    }
}
/// Run the dedicated helper. The initial check reads metadata only.
pub fn serve() -> Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    ensure!(args.len() == 3);
    let pid = args[1].parse::<u32>()?;
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT.0 | SECURITY_ANONYMOUS.0)
        .open(pipe_name(pid, &args[2])?)?;
    ensure!(connected_to_panel(&pipe, pid)?);
    ensure!(integrity(std::process::id())? > integrity(pid)?);
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    let _guard = Guard;
    let probe = skydive::probe().unwrap_or(Response::Unavailable);
    pipe.write_all(&[probe as u8])?;
    if probe == Response::Unavailable {
        return Ok(());
    }
    loop {
        let mut request = [0];
        if pipe.read_exact(&mut request).is_err() {
            return Ok(());
        }
        if request[0] == crate::reply::OP {
            let item = crate::Reply::read(&mut pipe)?;
            let response =
                crate::reply::handoff(&item, || pending(&pipe).is_ok()).unwrap_or(Response::Failed);
            pipe.write_all(&[response as u8])?;
            continue;
        }
        let action = decode(request[0])?;
        // The elevated process is never allowed to launch an application.
        let response =
            skydive::control(action, || pending(&pipe).is_ok()).unwrap_or(Response::Failed);
        pipe.write_all(&[response as u8])?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allow_only_fixed_commands_and_session_ids() {
        for value in 0..=255 {
            assert_eq!(decode(value).is_ok(), matches!(value, 1 | 2));
        }
        assert!(pipe_name(0, &"a".repeat(32)).is_err());
        assert!(pipe_name(1, "other").is_err());
        assert!(pipe_name(1, &"/".repeat(32)).is_err());
        assert!(pipe_name(1, &"9".repeat(32)).is_ok());
    }
}
