//! A single top-down DIB reused between frames. Alpha-zero pixels let clicks pass through.
use crate::anchor::{Anchor, Point};
use crate::mesh::{Canvas, Pulse};
use windows::{
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
    core::{Error, Result},
};

pub struct Layer {
    dib: Dib,
    canvas: Canvas,
    pub size: i32,
}
impl Layer {
    pub fn new(size: i32) -> Result<Self> {
        Ok(Self {
            dib: Dib::new(size, size)?,
            canvas: Canvas::new(size as usize),
            size,
        })
    }
    pub fn paint(
        &mut self,
        hwnd: HWND,
        placement: (Point, Anchor),
        time: f32,
        pulse: Pulse,
        transparency: u8,
        spin_seconds: f64,
    ) -> Result<()> {
        let (pos, anchor) = placement;
        let clip = anchor.clip(pos, self.size);
        let data = self.canvas.draw(time, pulse, transparency, spin_seconds);
        self.dib.update(hwnd, pos, data, clip, 255)
    }
}
pub struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u8,
    width: i32,
    height: i32,
}
impl Dib {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_win32());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut buffer = std::ptr::null_mut();
            let bitmap =
                match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut buffer, None, 0) {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = DeleteDC(dc);
                        return Err(e);
                    }
                };
            let previous = SelectObject(dc, bitmap.into());
            if previous.is_invalid() || buffer.is_null() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bitmap.into());
                return Err(Error::from_win32());
            }
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels: buffer.cast(),
                width,
                height,
            })
        }
    }
    pub fn update(
        &self,
        hwnd: HWND,
        pos: Point,
        data: &[u8],
        clip: RECT,
        opacity: u8,
    ) -> Result<()> {
        if data.len() != self.width as usize * self.height as usize * 4 {
            return Err(Error::from(E_INVALIDARG));
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // The Vec and DIB have the same dimensions and four bytes per pixel.
        unsafe {
            let pixels = std::slice::from_raw_parts_mut(self.pixels, data.len());
            pixels.copy_from_slice(data);
            if clip.right > clip.left {
                for row in clip.top..clip.bottom {
                    let start = (row * self.width + clip.left) as usize * 4;
                    pixels[start..start + (clip.right - clip.left) as usize * 4].fill(0);
                }
            }
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT { x: pos.x, y: pos.y }),
                Some(&SIZE {
                    cx: self.width,
                    cy: self.height,
                }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
