//! Target only the packaged Skydive app. No global keys or arbitrary window capture.
use crate::{Action, Response};
use anyhow::{Context, Result, bail, ensure};
use std::{path::PathBuf, thread, time::Duration};
use windows::{
    Management::Deployment::PackageManager,
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT},
        Graphics::Gdi::*,
        Media::Audio::*,
        Storage::Packaging::Appx::GetPackageFamilyName,
        System::{Com::*, Threading::*},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, Interface, PWSTR},
};

const FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
const HOST: &str = "WinUIDesktopWin32WindowClass";
const OVERLAY: &str = "OpenAI.Skydive.Overlay";
fn official(pid: u32) -> bool {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut name = [0; 256];
        let mut count = 256;
        let mut file = [0; 1024];
        let mut n = 1024;
        let ok = GetPackageFamilyName(handle, &mut count, Some(PWSTR(name.as_mut_ptr()))).is_ok()
            && String::from_utf16_lossy(&name[..count.saturating_sub(1) as usize]) == FAMILY
            && QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(file.as_mut_ptr()),
                &mut n,
            )
            .is_ok()
            && String::from_utf16_lossy(&file[..n as usize])
                .to_lowercase()
                .ends_with("\\skydive.exe");
        let _ = CloseHandle(handle);
        ok
    }
}
fn windows_of(class: &str) -> Vec<(HWND, u32)> {
    unsafe extern "system" fn collect(w: HWND, data: LPARAM) -> BOOL {
        // EnumWindows is synchronous, the vector outlives every invocation.
        unsafe {
            (*(data.0 as *mut Vec<HWND>)).push(w);
        }
        BOOL(1)
    }
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
        all.into_iter()
            .filter_map(|w| {
                if !IsWindowVisible(w).as_bool() {
                    return None;
                }
                let mut buf = [0; 128];
                let mut pid = 0;
                let n = GetClassNameW(w, &mut buf);
                if String::from_utf16_lossy(&buf[..n as usize]) != class {
                    return None;
                }
                GetWindowThreadProcessId(w, Some(&mut pid));
                official(pid).then_some((w, pid))
            })
            .collect()
    }
}
pub fn composer() -> Result<Option<(HWND, u32)>> {
    let mut found = windows_of(HOST).into_iter().filter(|(w, _)| {
        let mut buf = [0; 64];
        let n = unsafe { GetWindowTextW(*w, &mut buf) };
        String::from_utf16_lossy(&buf[..n as usize]) == "Skydive"
    });
    let first = found.next();
    ensure!(found.next().is_none(), "Há mais de uma janela do Skydive.");
    Ok(first)
}
pub fn overlay() -> Option<HWND> {
    let mut valid = windows_of(OVERLAY).into_iter().filter(|(hwnd, _)| unsafe {
        let mut affinity = 1;
        let mut rect = RECT::default();
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetWindowDisplayAffinity(*hwnd, &mut affinity).is_err()
            || affinity != 0
            || IsIconic(*hwnd).as_bool()
            || GetWindowRect(*hwnd, &mut rect).is_err()
            || !GetMonitorInfoW(
                MonitorFromWindow(*hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            )
            .as_bool()
        {
            return false;
        }
        let area = monitor.rcMonitor;
        (rect.right - rect.left) * 100 >= (area.right - area.left) * 88
            && (rect.bottom - rect.top) * 100 >= (area.bottom - area.top) * 88
    });
    let first = valid.next()?.0;
    valid.next().is_none().then_some(first)
}
pub(crate) fn launch() -> Result<()> {
    let packages = PackageManager::new()?
        .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(FAMILY))?;
    for package in packages {
        let path = PathBuf::from(package.InstalledPath()?.to_string())
            .join("app")
            .join("ChatGPT.exe");
        if path.is_file() {
            std::process::Command::new(path)
                .arg("--open-skydive")
                .spawn()?;
            return Ok(());
        }
    }
    bail!("Abra o Skydive e tente outra vez.")
}
pub fn listening(pid: u32) -> Result<bool> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let inputs = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        for i in 0..inputs.GetCount()? {
            let manager: IAudioSessionManager2 = inputs.Item(i)?.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for j in 0..sessions.GetCount()? {
                let s = sessions.GetSession(j)?;
                if s.GetState()? == AudioSessionStateActive
                    && s.cast::<IAudioSessionControl2>()?.GetProcessId()? == pid
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[derive(Default)]
pub(super) struct Controls {
    pub(super) editors: Vec<IUIAutomationElement>,
    pub(super) reveal: Option<IUIAutomationElement>,
    pub(super) start: Option<IUIAutomationElement>,
    pub(super) mute: Option<IUIAutomationElement>,
}
pub(super) fn controls(uia: &IUIAutomation, hwnd: HWND, pid: u32) -> Result<Controls> {
    let mut c = Controls::default();
    unsafe {
        let root = uia.ElementFromHandle(hwnd)?;
        let items = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
        for i in 0..items.Length()? {
            let elem = items.GetElement(i)?;
            if elem.CurrentProcessId()? as u32 != pid
                || !elem.CurrentIsEnabled()?.as_bool()
                || elem.CurrentIsOffscreen()?.as_bool()
            {
                continue;
            }
            let kind = elem.CurrentControlType()?;
            if kind == UIA_EditControlTypeId || kind == UIA_DocumentControlTypeId {
                if elem.CurrentIsKeyboardFocusable()?.as_bool()
                    && !elem.CurrentIsPassword()?.as_bool()
                    && !elem
                        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .is_ok_and(|v| v.CurrentIsReadOnly().is_ok_and(|r| r.as_bool()))
                {
                    c.editors.push(elem);
                }
            } else if kind == UIA_ButtonControlTypeId {
                let id = elem.CurrentAutomationId()?.to_string();
                let label = elem.CurrentName()?.to_string();
                match (id.as_str(), label.as_str()) {
                    ("Rest", _) | ("Orb", "Expand voice input" | "Expandir entrada de voz") => {
                        c.reveal = Some(elem)
                    }
                    (
                        "Mic",
                        "Speak to Skydive"
                        | "Falar com o Skydive"
                        | "Fale com o Skydive"
                        | "Falar com Skydive",
                    ) => c.start = Some(elem),
                    (
                        _,
                        "Mute microphone"
                        | "Stop Voice"
                        | "Stop voice input"
                        | "Silenciar microfone"
                        | "Desativar microfone"
                        | "Parar entrada de voz",
                    ) => c.mute = Some(elem),
                    _ => {}
                }
            }
        }
    }
    Ok(c)
}
pub(super) fn invoke(elem: &IUIAutomationElement) -> Result<()> {
    unsafe {
        elem.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
            .Invoke()?;
    }
    Ok(())
}

pub(crate) fn probe() -> Result<Response> {
    let (hwnd, pid) = composer()?.context("Skydive fechado.")?;
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let c = controls(&uia, hwnd, pid)?;
    Ok(
        if c.editors.len() == 1 && (c.start.is_some() || c.mute.is_some()) {
            Response::EditorAndMic
        } else if c.reveal.is_some() {
            Response::Compact
        } else if c.editors.len() == 1 || c.start.is_some() || c.mute.is_some() {
            Response::Partial
        } else {
            Response::Unavailable
        },
    )
}

pub(crate) fn control(action: Action, active: impl Fn() -> bool) -> Result<Response> {
    ensure!(active(), "Ação cancelada.");
    let wake = action == Action::Wake;
    let target = composer()?;
    let (hwnd, pid) = target.context("Abra o Skydive para usar este comando.")?;
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let check = || -> Result<()> {
        ensure!(
            active() && composer()? == target,
            "Janela alterada ou comando cancelado."
        );
        Ok(())
    };
    check()?;
    if wake {
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
    let mut expanded = false;
    let mut saw_editor = false;
    let mut saw_focus = false;
    let mut invoked = false;
    for _ in 0..10 {
        check()?;
        if !wake && !listening(pid)? {
            return Ok(Response::AlreadyMuted);
        }
        let mut c = controls(&uia, hwnd, pid)?;
        if !wake {
            for (other, id) in windows_of(HOST) {
                if id == pid
                    && other != hwnd
                    && let Ok(extra) = controls(&uia, other, pid)
                {
                    c.mute = c.mute.or(extra.mute);
                    c.reveal = c.reveal.or(extra.reveal);
                }
            }
            if let Some(button) = c.mute {
                check()?;
                invoke(&button)?;
                break;
            }
        } else if let [editor] = c.editors.as_slice() {
            saw_editor = true;
            unsafe {
                if !editor.CurrentHasKeyboardFocus()?.as_bool() || GetForegroundWindow() != hwnd {
                    let _ = editor.SetFocus();
                }
                thread::sleep(Duration::from_millis(60));
                if editor.CurrentHasKeyboardFocus()?.as_bool() && GetForegroundWindow() == hwnd {
                    saw_focus = true;
                    if listening(pid)? {
                        return Ok(Response::Listening);
                    }
                    if let Some(button) = c.start {
                        check()?;
                        invoke(&button)?;
                        invoked = true;
                        break;
                    }
                }
            }
        }
        if !expanded && let Some(b) = c.reveal {
            check()?;
            invoke(&b)?;
            expanded = true;
        }
        thread::sleep(Duration::from_millis(95));
    }
    if wake && !invoked {
        return Ok(if !saw_editor {
            Response::NoEditor
        } else if !saw_focus {
            Response::NoFocus
        } else {
            Response::NoButton
        });
    }
    for _ in 0..14 {
        check()?;
        if listening(pid)? == wake {
            if !wake {
                return Ok(Response::Muted);
            }
            let fields = controls(&uia, hwnd, pid)?.editors;
            if let [editor] = fields.as_slice() {
                unsafe {
                    if !editor.CurrentHasKeyboardFocus()?.as_bool() {
                        let _ = editor.SetFocus();
                    }
                    if editor.CurrentHasKeyboardFocus()?.as_bool() && GetForegroundWindow() == hwnd
                    {
                        return Ok(Response::Opened);
                    }
                }
            }
            return Ok(Response::ActiveWithoutFocus);
        }
        thread::sleep(Duration::from_millis(85));
    }
    Ok(if wake {
        Response::NoAudio
    } else {
        Response::MuteFailed
    })
}
