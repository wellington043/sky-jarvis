//! Narrow, per-session Skydive controls. The UI always owns the connection.
mod reply;
mod session;
pub use reply::Reply;
mod skydive;
use anyhow::{Context, Result, bail, ensure};
pub use session::serve;
pub use skydive::{composer, listening, overlay};
use std::{sync::Mutex, thread, time::Duration};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::*,
    System::Threading::*,
};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Access {
    Closed,
    Ready,
    Required,
    Authorized,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Action {
    Wake = 1,
    Mute = 2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
enum Response {
    EditorAndMic,
    Compact,
    Partial,
    Unavailable,
    Listening,
    Muted,
    AlreadyMuted,
    NoEditor,
    NoFocus,
    NoButton,
    ActiveWithoutFocus,
    NoAudio,
    MuteFailed,
    Failed,
    Opened,
    Occupied,
    Submitted,
    Uncertain,
}
impl Response {
    fn from_byte(id: u8) -> Result<Self> {
        use Response::*;
        [
            EditorAndMic,
            Compact,
            Partial,
            Unavailable,
            Listening,
            Muted,
            AlreadyMuted,
            NoEditor,
            NoFocus,
            NoButton,
            ActiveWithoutFocus,
            NoAudio,
            MuteFailed,
            Failed,
            Opened,
            Occupied,
            Submitted,
            Uncertain,
        ]
        .into_iter()
        .find(|r| *r as u8 == id)
        .context("Resposta desconhecida do auxiliar.")
    }
    fn message(self) -> Result<&'static str> {
        use Response::*;
        Ok(match self {
            EditorAndMic => "Acesso confirmado. O auxiliar encontrou a entrada e o botão de voz.",
            Compact => "Acesso confirmado. O Skydive está no modo compacto.",
            Partial => "O auxiliar encontrou parte dos controles. Expanda a entrada do Skydive.",
            Listening | Opened => "Entrada focada. O Skydive está ouvindo.",
            Muted => "Skydive silenciado. A escuta local permanece como estava.",
            AlreadyMuted => "O Skydive já está sem escutar.",
            NoEditor => bail!(
                "Entrada indisponível. Expanda o campo de texto do Skydive e tente novamente."
            ),
            NoFocus => bail!(
                "O Windows não transferiu o foco. Restaure a janela do Skydive e tente novamente."
            ),
            NoButton => bail!("Entrada focada, mas o botão de voz não está disponível no Skydive."),
            ActiveWithoutFocus => bail!(
                "Microfone ativo, mas o foco não foi confirmado. Clique na entrada do Skydive."
            ),
            NoAudio => bail!(
                "A entrada recebeu foco. Confira o acesso do Skydive ao microfone no Windows."
            ),
            MuteFailed => bail!("Não confirmei a pausa. Confira o microfone no Skydive."),
            Unavailable => bail!(
                "O auxiliar não encontrou os controles. Abra a entrada do Skydive e verifique novamente."
            ),
            Occupied => bail!("Já há texto no Skydive. O campo foi preservado."),
            Submitted => "Pedido encaminhado ao Skydive. Entrega ainda não confirmada.",
            Uncertain => "Envio incerto. Confira o Skydive e o WhatsApp antes de repetir.",
            Failed => bail!("O Skydive não respondeu. Confira se a janela ainda está aberta."),
        })
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

// TokenElevation alone misses UIAccess applications running at a higher integrity level.
fn integrity(pid: u32) -> Result<u32> {
    unsafe {
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?);
        let mut handle = HANDLE::default();
        OpenProcessToken(process.0, TOKEN_QUERY, &mut handle)?;
        let token = Handle(handle);
        let mut storage = [0usize; 128];
        let mut len = 0;
        GetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            Some(storage.as_mut_ptr().cast()),
            std::mem::size_of_val(&storage) as u32,
            &mut len,
        )?;
        ensure!(len as usize >= std::mem::size_of::<TOKEN_MANDATORY_LABEL>());
        // The OS supplied a TOKEN_MANDATORY_LABEL backed by the aligned storage above.
        let sid = (*storage.as_ptr().cast::<TOKEN_MANDATORY_LABEL>())
            .Label
            .Sid;
        ensure!(IsValidSid(sid).as_bool());
        let count = *GetSidSubAuthorityCount(sid) as u32;
        ensure!(count > 0);
        Ok(*GetSidSubAuthority(sid, count - 1))
    }
}
fn compare(current: u32, target: u32) -> Access {
    if target > current {
        Access::Required
    } else {
        Access::Ready
    }
}
fn detect() -> Result<Access> {
    let Some((_, pid)) = skydive::composer()? else {
        return Ok(Access::Closed);
    };
    Ok(compare(integrity(std::process::id())?, integrity(pid)?))
}

pub struct ControlResult {
    pub message: &'static str,
    /// True only when this command started an inactive microphone.
    pub opened: bool,
}

#[derive(Default)]
pub struct Bridge(Mutex<Option<session::Channel>>);
impl Bridge {
    pub fn status(&self) -> Access {
        if let Ok(mut lock) = self.0.lock() {
            if lock.as_ref().is_some_and(session::Channel::alive) {
                return Access::Authorized;
            }
            *lock = None;
        }
        detect().unwrap_or(Access::Unknown)
    }
    /// Call only after an explicit request in the UI.
    pub fn authorize(&self) -> Result<&'static str> {
        ensure!(
            self.status() == Access::Required,
            "O Skydive não requer autorização neste momento."
        );
        let (channel, result) = session::Channel::request()?;
        let message = result.message()?;
        *self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("Reabra o painel."))? = Some(channel);
        Ok(message)
    }
    pub fn disconnect(&self) {
        if let Ok(mut channel) = self.0.lock() {
            *channel = None;
        }
    }
    pub fn control(&self, action: Action, active: impl Fn() -> bool) -> Result<ControlResult> {
        let response = self.send(action, active)?;
        Ok(ControlResult {
            message: response.message()?,
            opened: response == Response::Opened,
        })
    }
    fn send(&self, action: Action, active: impl Fn() -> bool) -> Result<Response> {
        ensure!(active(), "Ação cancelada.");
        if skydive::composer()?.is_none() && action == Action::Wake {
            skydive::launch().context("Abra o Skydive e tente novamente.")?;
            for _ in 0..40 {
                thread::sleep(Duration::from_millis(100));
                if !active() || skydive::composer()?.is_some() {
                    break;
                }
            }
        }
        ensure!(active(), "Ação cancelada.");
        match detect().unwrap_or(Access::Unknown) {
            Access::Closed => bail!("Abra o Skydive para usar este comando."),
            Access::Required => {
                let mut lock = self
                    .0
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Reabra o painel."))?;
                let channel = lock.as_mut().context(
                    "Clique em Autorizar acesso no painel e confirme a solicitação do Windows.",
                )?;
                ensure!(active(), "Ação cancelada.");
                match channel.send(action, active) {
                    Ok(result) => Ok(result),
                    Err(e) => {
                        *lock = None;
                        Err(e)
                    }
                }
            }
            _ => skydive::control(action, active).context(
                "Não consegui acessar os controles do Skydive. Reabra a entrada e tente outra vez.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompt_only_for_known_higher_integrity() {
        assert_eq!(compare(8192, 12288), Access::Required);
        assert_eq!(compare(8192, 8192), Access::Ready);
        assert_eq!(compare(12288, 8192), Access::Ready);
    }
    #[test]
    fn distinguish_opened_from_already_listening_on_both_sides() {
        for response in [Response::Listening, Response::Opened] {
            let decoded = Response::from_byte(response as u8).unwrap();
            assert_eq!(decoded, response);
            assert!(decoded.message().is_ok());
        }
        assert_ne!(Response::Listening as u8, Response::Opened as u8);
    }
    #[test]
    fn control_failures_are_specific() {
        assert!(Response::from_byte(255).is_err());
        for status in [
            Response::NoEditor,
            Response::NoFocus,
            Response::NoButton,
            Response::NoAudio,
            Response::MuteFailed,
        ] {
            assert!(
                !status
                    .message()
                    .unwrap_err()
                    .to_string()
                    .contains("permissões")
            );
        }
    }
}
