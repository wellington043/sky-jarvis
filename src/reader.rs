//! Opt-in OCR. Only the verified Skydive overlay may become a capture item.
use crate::{
    commands::{Skip, reading, stable},
    skydive,
};
use anyhow::{Context, Result, ensure};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::{
    Globalization::Language,
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        Imaging::*,
    },
    Media::Ocr::OcrEngine,
    Storage::Streams::{Buffer, DataReader, DataWriter},
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::{
            Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
    core::{HSTRING, Interface, factory},
};

struct Session {
    target: HWND,
    pool: Direct3D11CaptureFramePool,
    capture: GraphicsCaptureSession,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.capture.Close();
        let _ = self.pool.Close();
    }
}
impl Session {
    fn start(target: HWND) -> Result<Self> {
        let mut raw = None;
        let (dev, item): (IDirect3DDevice, GraphicsCaptureItem) = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut raw),
                None,
                None,
            )?;
            let dxgi = raw
                .context("Direct3D indisponível.")?
                .cast::<IDXGIDevice>()?;
            let dev = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let factory = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            ensure!(skydive::overlay() == Some(target), "A janela mudou.");
            (dev, factory.CreateForWindow(target)?)
        };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &dev,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            item.Size()?,
        )?;
        let capture = pool.CreateCaptureSession(&item)?;
        capture.SetIsCursorCaptureEnabled(false)?;
        capture.StartCapture()?;
        Ok(Self {
            target,
            pool,
            capture,
        })
    }

    // None means no new frame. Some("") means the reply has disappeared.
    fn read(&self, ocr: &OcrEngine) -> Result<Option<String>> {
        let Ok(frame) = self.pool.TryGetNextFrame() else {
            return Ok(None);
        };
        let image = SoftwareBitmap::CreateCopyWithAlphaFromSurfaceAsync(
            &frame.Surface()?,
            BitmapAlphaMode::Premultiplied,
        )?
        .get()?;
        frame.Close()?;
        let (w, h) = (image.PixelWidth()? as usize, image.PixelHeight()? as usize);
        ensure!(
            w > 0 && h > 0 && w * h <= 35_000_000,
            "Tamanho de janela incompatível."
        );
        let n = (w * h * 4) as u32;
        let buffer = Buffer::Create(n)?;
        image.CopyToBuffer(&buffer)?;
        image.Close()?;
        let mut bytes = vec![0; n as usize];
        DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
        Ok(Some(recognize_overlay(ocr, &bytes, w, h)?))
    }
}

fn recognize_overlay(ocr: &OcrEngine, bytes: &[u8], w: usize, h: usize) -> Result<String> {
    let Some((gray, width, height)) = crop(bytes, w, h) else {
        return Ok(String::new());
    };
    let writer = DataWriter::new()?;
    writer.WriteBytes(&gray)?;
    let text_image = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Gray8,
        width as i32,
        height as i32,
    )?;
    let text = ocr.RecognizeAsync(&text_image)?.get()?.Text()?.to_string();
    text_image.Close()?;
    Ok(text)
}

fn crop(pixels: &[u8], width: usize, height: usize) -> Option<(Vec<u8>, usize, usize)> {
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    let (mut transparent, mut balance) = (0, 0i32);
    let luma = |p: &[u8]| ((p[0] as u16 + 2 * p[1] as u16 + p[2] as u16) / 4) as u8;
    for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if p[3] < 12 {
            transparent += 1;
        }
        if p[3] <= 85 {
            continue;
        }
        let (x, y) = (i % width, i / width);
        left = left.min(x);
        right = right.max(x + 1);
        top = top.min(y);
        bottom = bottom.max(y + 1);
        balance += if luma(p) > 125 { 1 } else { -1 };
    }
    if transparent * 2 < width * height || right < left + 18 || bottom < top + 7 {
        return None;
    }
    let scale = if (right - left).max(bottom - top) <= 1200 {
        2
    } else {
        1
    };
    let (w, h) = ((right - left) * scale + 32, (bottom - top) * scale + 32);
    let mut output = vec![255; w * h];
    for y in top..bottom {
        for x in left..right {
            let p = &pixels[(y * width + x) * 4..][..4];
            if p[3] <= 85 {
                continue;
            }
            let v = if balance >= 0 { 255 - luma(p) } else { luma(p) };
            for j in 0..scale {
                let idx = ((y - top) * scale + 16 + j) * w + (x - left) * scale + 16;
                output[idx..idx + scale].fill(v);
            }
        }
    }
    Some((output, w, h))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    WaitingWindow,
    WaitingText,
    MissingPrefix,
    Sensitive,
    Recognized,
    Sent,
    Failure,
}

pub fn watch(
    marked: bool,
    active: impl Fn() -> bool,
    say: impl Fn(String),
    notify: impl Fn(State),
) -> Result<()> {
    let mut last = None;
    let mut report = |state| {
        if last != Some(state) {
            notify(state);
            last = Some(state);
        }
    };
    report(State::WaitingWindow);
    let ocr = OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("pt-BR"))?)
        .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
        .context("Instale o reconhecimento de texto do Windows.")?;
    let mut session: Option<Session> = None;
    let mut sent = String::new();
    let mut candidate = String::new();
    let mut changed = Instant::now();
    while active() {
        thread::sleep(Duration::from_millis(155));
        if !active() {
            break;
        }
        let Some(target) = skydive::overlay() else {
            if session.is_some() {
                changed = Instant::now();
            }
            if changed.elapsed() >= Duration::from_secs(2) {
                sent.clear();
                report(State::WaitingWindow);
            }
            session = None;
            candidate.clear();
            continue;
        };
        if session.as_ref().is_none_or(|s| s.target != target) {
            report(State::WaitingText);
            session = Some(
                Session::start(target).context("O Windows não permitiu a leitura da resposta.")?,
            );
            candidate.clear();
            continue;
        }
        if let Some(raw) = session.as_ref().unwrap().read(&ocr)? {
            match reading(&raw, marked) {
                Ok(next) if next != candidate => {
                    candidate = next;
                    changed = Instant::now();
                    report(State::Recognized);
                }
                Ok(_) => {}
                Err(reason) => {
                    if !candidate.is_empty() {
                        changed = Instant::now();
                    }
                    candidate.clear();
                    match reason {
                        Skip::Empty => report(State::WaitingText),
                        Skip::MissingPrefix => report(State::MissingPrefix),
                        Skip::Sensitive => report(State::Sensitive),
                    }
                }
            }
        }
        if candidate.is_empty() && changed.elapsed() > Duration::from_secs(2) {
            sent.clear()
        }
        let delay = if candidate.ends_with(['.', '?', '!']) {
            230
        } else {
            510
        };
        if !candidate.is_empty()
            && changed.elapsed() >= Duration::from_millis(delay)
            && let Some(tail) = stable(&sent, &candidate)
            && active()
        {
            sent.clone_from(&candidate);
            say(tail);
            report(State::Sent);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Windows OCR language and Segoe UI"]
    fn offline_ocr_to_reading_filter() -> Result<()> {
        use ab_glyph::{Font, FontRef, ScaleFont, point};
        crate::speech::in_apartment(|| {
            let ocr = OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from(
                "pt-BR",
            ))?)
            .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())?;
            let file = std::path::PathBuf::from(
                std::env::var_os("WINDIR").context("Missing Windows folder")?,
            )
            .join("Fonts")
            .join("segoeui.ttf");
            let data = std::fs::read(file)?;
            let face = FontRef::try_from_slice(&data)?;
            let font = face.as_scaled(39.);
            let phrase = "O trabalho terminou.";
            let mut pixels = vec![0; 960 * 220 * 4];
            let mut x = 36.;
            for c in phrase.chars() {
                let mut glyph = font.scaled_glyph(c);
                glyph.position = point(x, 100.);
                x += font.h_advance(glyph.id);
                if let Some(shape) = face.outline_glyph(glyph) {
                    let rect = shape.px_bounds();
                    shape.draw(|x, y, a| {
                        let idx = ((rect.min.y as usize + y as usize) * 960
                            + rect.min.x as usize
                            + x as usize)
                            * 4;
                        pixels[idx..idx + 4].fill((255. * a) as u8);
                    });
                }
            }
            let recognized = recognize_overlay(&ocr, &pixels, 960, 220)?;
            let answer = reading(&recognized, false).expect("common text should reach the voice");
            assert_eq!(
                crate::commands::clean(&answer),
                crate::commands::clean(phrase)
            );
            assert_eq!(reading(&recognized, true), Err(Skip::MissingPrefix));
            Ok(())
        })
    }

    #[test]
    fn never_ocr_an_opaque_surface() {
        assert!(crop(&vec![255; 80 * 60 * 4], 80, 60).is_none());
        let mut layer = vec![0; 80 * 60 * 4];
        layer[..80 * 8 * 4].fill(255);
        assert!(crop(&layer, 80, 60).is_some());
        assert!(crop(&vec![0; 80 * 60 * 4], 80, 60).is_none());
    }
}
