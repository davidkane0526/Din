//! 贴图的存档：退出时记下还开着的贴图，下次启动照原样摆回去。
//!
//! 图片按编号各存一个 PNG，内容不变就不重写；`index.tsv` 记下每张贴图的位置和样子。

use std::fs;
use std::path::{Path, PathBuf};

use din_core::{CapturedFrame, PhysicalPoint};

use crate::config::AppConfig;
use crate::safe_file::write_atomic;

/// 一张贴图除了图片以外的全部状态。
#[derive(Debug, Clone, PartialEq)]
pub struct SavedPin {
    /// 图片编号；旋转、标注后换新的编号。
    pub image: u64,
    /// 图片左上角在桌面上的物理像素位置，不含外框光晕。
    pub origin: PhysicalPoint,
    pub scale: f32,
    pub opacity: u8,
    pub collapsed: bool,
    pub topmost: bool,
    pub click_through: bool,
    pub hidden: bool,
}

pub fn default_dir() -> PathBuf {
    AppConfig::app_data_dir().join("pins")
}

pub fn image_path(dir: &Path, image: u64) -> PathBuf {
    dir.join(format!("pin_{image}.png"))
}

impl SavedPin {
    fn to_line(&self) -> String {
        let flags = [
            (self.collapsed, 'c'),
            (self.topmost, 't'),
            (self.click_through, 'k'),
            (self.hidden, 'h'),
        ];
        let flags: String = flags.iter().filter(|f| f.0).map(|f| f.1).collect();
        format!(
            "{}\t{}\t{}\t{}\t{}\t-{flags}\n",
            self.image, self.origin.x, self.origin.y, self.scale, self.opacity
        )
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.split('\t');
        let mut next = || parts.next();
        let image = next()?.parse().ok()?;
        let origin = PhysicalPoint::new(next()?.parse().ok()?, next()?.parse().ok()?);
        let scale: f32 = next()?.parse().ok()?;
        let opacity: u8 = next()?.parse().ok()?;
        let flags = next()?;
        Some(Self {
            image,
            origin,
            scale: if scale.is_finite() {
                scale.clamp(0.2, 5.0)
            } else {
                1.0
            },
            opacity: opacity.max(51),
            collapsed: flags.contains('c'),
            topmost: flags.contains('t'),
            click_through: flags.contains('k'),
            hidden: flags.contains('h'),
        })
    }
}

/// 存下当前全部贴图，`new_images` 是还没写过盘的图片。没列在 `pins` 里的旧图片会删掉。
pub fn save(
    dir: &Path,
    pins: &[SavedPin],
    new_images: &[(u64, CapturedFrame)],
) -> Result<(), String> {
    if pins.is_empty() && !dir.is_dir() {
        return Ok(());
    }
    for (image, frame) in new_images {
        let png = frame.encode_png().map_err(|e| e.to_string())?;
        write_atomic(&image_path(dir, *image), &png).map_err(|e| e.to_string())?;
    }
    // 先写好图片再写索引，最后才删旧图：任何时候中断，索引里的图片都在。
    let index: String = pins.iter().map(SavedPin::to_line).collect();
    write_atomic(&dir.join("index.tsv"), index.as_bytes()).map_err(|e| e.to_string())?;
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        let ours = name.starts_with("pin_") && name.contains(".png");
        if ours && !pins.iter().any(|p| name == format!("pin_{}.png", p.image)) {
            let _ = fs::remove_file(file.path());
        }
    }
    Ok(())
}

/// 读回上次存下的贴图，图片同时解码；打不开的跳过。
pub fn load(dir: &Path) -> Vec<(SavedPin, CapturedFrame)> {
    let index = fs::read_to_string(dir.join("index.tsv")).unwrap_or_default();
    let read = |pin: SavedPin| {
        let png = fs::read(image_path(dir, pin.image)).ok()?;
        let frame = CapturedFrame::decode_png(pin.origin, &png)?;
        Some((pin, frame))
    };
    std::thread::scope(|scope| {
        let jobs: Vec<_> = index
            .lines()
            .filter_map(SavedPin::from_line)
            .map(|pin| scope.spawn(move || read(pin)))
            .collect();
        jobs.into_iter()
            .filter_map(|job| job.join().ok().flatten())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use din_core::PhysicalRect;

    fn frame(shade: u8) -> CapturedFrame {
        let bounds = PhysicalRect::new(0, 0, 40 + u32::from(shade), 30);
        let pixel = [shade, 9, shade / 2, 255];
        CapturedFrame::new(bounds, pixel.repeat(bounds.width as usize * 30)).unwrap()
    }

    #[test]
    fn pins_come_back_exactly_and_closed_ones_do_not() {
        let dir = std::env::temp_dir().join(format!("din_pins_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // 从没贴过图，不留空文件夹。
        save(&dir, &[], &[]).unwrap();
        assert!(!dir.exists());

        let looks = [
            (1.0, 255, false, true, false, false),
            (0.31, 51, false, false, false, false),
            (2.593_742_5, 178, false, true, true, false),
            (1.1, 205, true, true, false, false),
            (4.998, 130, false, false, false, true),
        ];
        let mut pins = Vec::new();
        let mut images = Vec::new();
        for (i, (scale, opacity, collapsed, topmost, click_through, hidden)) in (0u8..).zip(looks) {
            let image = 100 + u64::from(i);
            pins.push(SavedPin {
                image,
                origin: PhysicalPoint::new(-1920 + i32::from(i) * 7, 33),
                scale,
                opacity,
                collapsed,
                topmost,
                click_through,
                hidden,
            });
            images.push((image, frame(i)));
        }
        save(&dir, &pins, &images).unwrap();
        let back = load(&dir);
        assert_eq!(back.len(), 5);
        for (i, (pin, image)) in back.iter().enumerate() {
            assert_eq!(pin, &pins[i]);
            assert!(image.bgra == images[i].1.bgra);
            assert_eq!((image.bounds.x, image.bounds.y), (pin.origin.x, 33));
        }

        // 关掉两张、挪动一张：图片不用重写，关掉的连图片一起删掉。
        pins.drain(1..3);
        pins[0].origin.x = 5;
        save(&dir, &pins, &[]).unwrap();
        let back: Vec<SavedPin> = load(&dir).into_iter().map(|p| p.0).collect();
        assert_eq!(back, pins);
        assert!(!image_path(&dir, 101).exists() && image_path(&dir, 104).exists());

        // 坏掉的一行、坏掉的图片不影响其他贴图。
        fs::write(image_path(&dir, 103), b"broken").unwrap();
        let index = fs::read_to_string(dir.join("index.tsv")).unwrap();
        fs::write(dir.join("index.tsv"), format!("??\n{index}7\t1")).unwrap();
        assert_eq!(load(&dir).len(), 2);

        save(&dir, &[], &[]).unwrap();
        assert!(load(&dir).is_empty() && !image_path(&dir, 100).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn nonsense_values_are_brought_back_into_range() {
        let pin = SavedPin::from_line("1\t2\t3\tNaN\t0\t-t").unwrap();
        assert_eq!((pin.scale, pin.opacity, pin.topmost), (1.0, 51, true));
        assert!(SavedPin::from_line("1\t2\t3\t1.0").is_none());
    }
}
