//! Observe levels of existing voice sessions. No capture client or loopback.
use crate::mesh::Pulse;
use std::time::Instant;
use windows::{
    Win32::{
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::Com::*,
    },
    core::{Interface, Result},
};

fn matches_process(pid: u32, targets: [Option<u32>; 2]) -> bool {
    pid != 0 && targets.contains(&Some(pid))
}
struct Meter {
    input: bool,
    session: IAudioSessionControl,
    peak: IAudioMeterInformation,
}
pub struct Meters {
    devices: IMMDeviceEnumerator,
    list: Vec<Meter>,
    targets: [Option<u32>; 2],
    last: Option<Instant>,
}
impl Meters {
    pub fn new() -> Result<Self> {
        let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        Ok(Self {
            devices,
            list: Vec::new(),
            targets: [None, None],
            last: None,
        })
    }
    pub fn set_targets(&mut self, targets: [Option<u32>; 2]) {
        if self.targets != targets {
            self.list.clear();
            self.targets = targets;
            self.last = None;
        }
    }
    fn refresh(&mut self) {
        self.last = Some(Instant::now());
        self.list.clear();
        if self.targets == [None, None] {
            return;
        }
        unsafe {
            for flow in [eCapture, eRender] {
                let Ok(all) = self.devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
                    continue;
                };
                for i in 0..all.GetCount().unwrap_or(0) {
                    let Ok(dev) = all.Item(i) else { continue };
                    let Ok(manager) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                    else {
                        continue;
                    };
                    let Ok(sessions) = manager.GetSessionEnumerator() else {
                        continue;
                    };
                    for j in 0..sessions.GetCount().unwrap_or(0) {
                        let Ok(session) = sessions.GetSession(j) else {
                            continue;
                        };
                        let Ok(control) = session.cast::<IAudioSessionControl2>() else {
                            continue;
                        };
                        if !matches_process(control.GetProcessId().unwrap_or(0), self.targets) {
                            continue;
                        }
                        let Ok(peak) = session.cast::<IAudioMeterInformation>() else {
                            continue;
                        };
                        self.list.push(Meter {
                            input: flow == eCapture,
                            session,
                            peak,
                        });
                    }
                }
            }
        }
    }
    pub fn sample(&mut self) -> Pulse {
        let period = if self.list.is_empty() { 200 } else { 350 };
        if self
            .last
            .is_none_or(|old| old.elapsed().as_millis() >= period)
        {
            self.refresh();
        }
        let mut now = Pulse::default();
        for m in &self.list {
            unsafe {
                if m.session.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let level = m.peak.GetPeakValue().unwrap_or_default().clamp(0., 1.);
                if m.input {
                    now.input = now.input.max(level);
                } else {
                    now.output = now.output.max(level);
                }
            }
        }
        now
    }
}

#[derive(Default)]
pub struct Envelope(pub Pulse);
impl Envelope {
    pub fn update(&mut self, dt: f32, raw: Pulse) -> Pulse {
        fn filter(before: f32, next: f32, dt: f32) -> f32 {
            let tau = if next > before { 0.035 } else { 0.16 };
            before + (next - before) * (1. - (-dt / tau).exp())
        }
        let voice = ((raw.output - 0.001) / 0.36).clamp(0., 1.).sqrt();
        self.0.output = filter(self.0.output, voice, dt);
        // Never drive the microphone animation with the sound of a reply.
        let mic = if self.0.output > 0.03 {
            0.
        } else {
            ((raw.input - 0.008) / 0.24).clamp(0., 1.).sqrt()
        };
        self.0.input = filter(self.0.input, mic, dt);
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_unrelated_sessions_and_system_audio() {
        let targets = [Some(31), None];
        assert!(matches_process(31, targets));
        assert!(!matches_process(61, targets));
        assert!(!matches_process(0, [Some(0), None]));
    }
    #[test]
    fn follows_speech_and_releases_without_ambient_flicker() {
        let mut e = Envelope::default();
        let noise = Pulse {
            input: 0.004,
            output: 0.,
        };
        assert_eq!(e.update(0.05, noise).strength(), 0.);
        let loud = e.update(
            0.09,
            Pulse {
                input: 0.22,
                output: 0.,
            },
        );
        assert!(loud.input > 0.8 && loud.output == 0.);
        let speaking = e.update(
            0.25,
            Pulse {
                input: 0.23,
                output: 0.39,
            },
        );
        assert!(speaking.input < 0.25 && speaking.output > 0.90);
        assert!(e.update(1., noise).strength() < 0.01);
    }
}
