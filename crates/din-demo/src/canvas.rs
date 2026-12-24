//! 内存画布，代替真实平台的窗口与后备缓冲。

use std::cell::RefCell;
use std::path::Path;

use din_ui_core::paint::PaintTarget;
use din_ui_core::text::{FontSet, TextRun, TextSurface};
use din_ui_core::window::FloatingWindow;

pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
    pub fonts: FontSet,
}

impl Canvas {
    pub fn new(width: i32, height: i32, scale: f32) -> Self {
        Self {
            width,
            height,
            bgra: vec![0; (width * height * 4) as usize],
            fonts: FontSet::new(scale),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        save_png(path, self.width as u32, self.height as u32, &self.bgra)
    }
}

impl PaintTarget for Canvas {
    fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.bgra
    }

    fn draw_texts(&mut self, runs: &[TextRun]) {
        let mut surface = TextSurface {
            pixels: &mut self.bgra,
            width: self.width,
            height: self.height,
        };
        self.fonts.draw_runs(&mut surface, runs);
    }
}

/// 把悬浮窗口合成到一块浅灰背景上，便于查看圆角与半透明。
pub struct DemoWindow {
    scale: f32,
    pub shown: RefCell<Canvas>,
}

impl DemoWindow {
    pub fn new(width: i32, height: i32, scale: f32) -> Self {
        let mut canvas = Canvas::new(width, height, scale);
        canvas.bgra.fill(0xDC);
        Self {
            scale,
            shown: RefCell::new(canvas),
        }
    }
}

impl FloatingWindow for DemoWindow {
    fn scale_factor(&self) -> f32 {
        self.scale
    }

    fn present(
        &self,
        pos: Option<(i32, i32)>,
        size: (i32, i32),
        premul_bgra: &[u8],
        fonts: &FontSet,
        texts: &[TextRun],
    ) {
        let mut pixels = premul_bgra.to_vec();
        let mut surface = TextSurface {
            pixels: &mut pixels,
            width: size.0,
            height: size.1,
        };
        fonts.draw_runs(&mut surface, texts);

        let canvas = &mut *self.shown.borrow_mut();
        let (left, top) = pos.unwrap_or_default();
        for y in 0..size.1.min(canvas.height - top) {
            for x in 0..size.0.min(canvas.width - left) {
                let from = ((y * size.0 + x) * 4) as usize;
                let to = (((top + y) * canvas.width + left + x) * 4) as usize;
                let rest = 255 - pixels[from + 3] as u32;
                for c in 0..4 {
                    let under = canvas.bgra[to + c] as u32 * rest / 255;
                    canvas.bgra[to + c] = (pixels[from + c] as u32 + under).min(255) as u8;
                }
            }
        }
    }

    fn exclude_from_capture(&self) -> bool {
        false
    }
}

pub fn save_png(
    path: &Path,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut rgb = Vec::with_capacity(bgra.len() / 4 * 3);
    for px in bgra.as_chunks::<4>().0 {
        rgb.extend([px[2], px[1], px[0]]);
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header()?.write_image_data(&rgb)?;
    Ok(())
}
