//! GIF89a 动图编码器，纯 Rust 实现，各平台通用。

mod frame;
mod lzw;
mod palette;

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use din_core::CapturedFrame;

use self::frame::{diff_bounds, scale_bgra, QuantizedFrame};
use self::lzw::write_lzw_subblocks;
use self::palette::{palette_and_lut, quantize};

/// 录屏配置
#[derive(Debug, Clone, Copy)]
pub struct RecordConfig {
    /// 目标帧率（如 15 / 24 / 30 / 60）
    pub fps: u32,
    /// 最大缓存帧数，防止长时间录制内存无限增长
    pub max_frames: usize,
}

impl Default for RecordConfig {
    fn default() -> Self {
        Self {
            fps: 15,
            max_frames: 900,
        }
    }
}

/// 轻量级区域录屏与 GIF89a 动图编码器（零外部依赖）
///
/// 采集时直接将 BGRA 量化为 256 色索引帧（每像素仅 1 字节，大幅降低内存占用），
/// 录制结束时通过 LZW 压缩输出标准 GIF89a 动画。
pub struct GifRecorder {
    width: u16,
    height: u16,
    config: RecordConfig,
    frames: Vec<QuantizedFrame>,
    /// 上一帧完整 BGRA 画面，用于计算帧间变化矩形。
    prev: Vec<u8>,
}

impl GifRecorder {
    pub fn new(width: u32, height: u32, config: RecordConfig) -> Self {
        Self {
            width: width.min(u16::MAX as u32) as u16,
            height: height.min(u16::MAX as u32) as u16,
            config,
            frames: Vec::new(),
            prev: Vec::new(),
        }
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// 追加一帧 BGRA 画面；若已达到上限则忽略后续帧以保护内存
    pub fn push_frame(&mut self, frame: &CapturedFrame, delay_ms: u32) -> bool {
        if self.frames.len() >= self.config.max_frames {
            return false;
        }
        let fw = frame.width();
        let fh = frame.height();
        let w = self.width as usize;
        let h = self.height as usize;
        if fw == 0 || fh == 0 || w == 0 || h == 0 {
            return false;
        }
        // 尺寸不一致时先缩放到录制尺寸（正常路径不会发生）。
        let owned;
        let bgra: &[u8] = if fw as usize == w && fh as usize == h {
            &frame.bgra
        } else {
            owned = scale_bgra(&frame.bgra, fw as usize, fh as usize, w, h);
            &owned
        };
        let delay_cs = ((delay_ms + 5) / 10).clamp(2, 600) as u16;

        // 首帧（或尺寸变化）：整帧写入，并按本帧内容建调色板。
        if self.prev.len() != bgra.len() {
            let (palette, lut) = palette_and_lut(bgra, w, 0, 0, w, h);
            let indices = quantize(bgra, w, 0, 0, w, h, &lut);
            self.frames.push(QuantizedFrame {
                left: 0,
                top: 0,
                width: w as u16,
                height: h as u16,
                indices,
                palette,
                delay_cs,
            });
            self.prev = bgra.to_vec();
            return true;
        }

        // 帧差：找出与上一帧的差异包围盒，只编码这块矩形（GIF 局部帧）。
        let (min_x, max_x, min_y, max_y) = diff_bounds(&self.prev, bgra, w, h);

        if min_x > max_x {
            // 画面完全没变：把这段时间并入上一帧的停留时长。
            if let Some(last) = self.frames.last_mut() {
                last.delay_cs = last.delay_cs.saturating_add(delay_cs);
            }
            self.prev = bgra.to_vec();
            return true;
        }

        let cw = max_x - min_x + 1;
        let ch = max_y - min_y + 1;
        // 调色板按变化区域的实际内容生成，保证该区域的 256 色都用得上。
        let (palette, lut) = palette_and_lut(bgra, w, min_x, min_y, cw, ch);
        let indices = quantize(bgra, w, min_x, min_y, cw, ch, &lut);
        self.frames.push(QuantizedFrame {
            left: min_x as u16,
            top: min_y as u16,
            width: cw as u16,
            height: ch as u16,
            indices,
            palette,
            delay_cs,
        });
        self.prev = bgra.to_vec();
        true
    }

    /// 将所有录制帧编码为 GIF89a 文件并落盘
    pub fn save_gif(&self, path: &Path) -> io::Result<()> {
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        self.encode_gif(&mut writer)?;
        writer.flush()
    }

    /// 编码为 GIF89a 字节流
    pub fn encode_gif<W: Write>(&self, w: &mut W) -> io::Result<()> {
        // 1. Header: GIF89a
        w.write_all(b"GIF89a")?;

        // 2. Logical Screen Descriptor（不写全局调色板，逐帧使用局部调色板）
        w.write_all(&self.width.to_le_bytes())?;
        w.write_all(&self.height.to_le_bytes())?;
        w.write_all(&[0x00, 0x00, 0x00])?;

        // 4. NETSCAPE2.0 Application Extension (无限循环播放)
        w.write_all(&[
            0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0',
            0x03, 0x01, 0x00, 0x00, 0x00,
        ])?;

        // 5. 先并行压缩每帧 LZW 数据（帧间互不依赖），再顺序写入文件。
        //    单线程时 89 帧要 ~20 秒，这里按帧分块并行可把大头压到核数分之一。
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(8);
        let compressed: Vec<Vec<u8>> = if threads > 1 && self.frames.len() > 1 {
            let per = self.frames.len().div_ceil(threads);
            std::thread::scope(|scope| -> io::Result<Vec<Vec<u8>>> {
                let mut handles = Vec::new();
                for chunk in self.frames.chunks(per) {
                    handles.push(scope.spawn(move || -> io::Result<Vec<Vec<u8>>> {
                        chunk
                            .iter()
                            .map(|f| {
                                let mut buf = Vec::new();
                                write_lzw_subblocks(&mut buf, &f.indices)?;
                                Ok(buf)
                            })
                            .collect()
                    }));
                }
                let mut out = Vec::with_capacity(self.frames.len());
                for handle in handles {
                    out.extend(handle.join().unwrap()?);
                }
                Ok(out)
            })?
        } else {
            self.frames
                .iter()
                .map(|f| {
                    let mut buf = Vec::new();
                    write_lzw_subblocks(&mut buf, &f.indices)?;
                    Ok(buf)
                })
                .collect::<io::Result<Vec<_>>>()?
        };

        // 6. 逐帧写入 Graphic Control Extension + Image Descriptor + LZW 数据
        for (frame, data) in self.frames.iter().zip(compressed.iter()) {
            // Graphic Control Extension
            w.write_all(&[0x21, 0xF9, 0x04, 0x04])?;
            w.write_all(&frame.delay_cs.to_le_bytes())?;
            w.write_all(&[0x00, 0x00])?;

            // Image Descriptor（局部帧 + 局部调色板：只写相对上一帧的变化矩形）
            w.write_all(&[0x2C])?;
            w.write_all(&frame.left.to_le_bytes())?;
            w.write_all(&frame.top.to_le_bytes())?;
            w.write_all(&frame.width.to_le_bytes())?;
            w.write_all(&frame.height.to_le_bytes())?;
            // Local Color Table Flag(1) | Interlace(0) | Sort(0) | Reserved(0) | Size(7 => 256)
            w.write_all(&[0x87])?;
            let mut table = [0u8; 768];
            for (i, p) in frame.palette.iter().take(256).enumerate() {
                table[i * 3] = p[0];
                table[i * 3 + 1] = p[1];
                table[i * 3 + 2] = p[2];
            }
            w.write_all(&table)?;

            // LZW 最小码长 = 8
            w.write_all(&[8u8])?;
            w.write_all(data)?;
            w.write_all(&[0x00])?; // Block Terminator
        }

        // 7. GIF Trailer
        w.write_all(&[0x3B])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use din_core::PhysicalRect;

    #[test]
    fn encodes_valid_gif89a_animation() {
        let w = 32u32;
        let h = 24u32;
        let mut rec = GifRecorder::new(w, h, RecordConfig::default());
        for i in 0..3u8 {
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            for px in bgra.as_chunks_mut::<4>().0 {
                px[0] = i * 80;
                px[1] = 120;
                px[2] = 200u8.saturating_sub(i * 50);
                px[3] = 255;
            }
            let frame = CapturedFrame {
                transparent: false,
                bounds: PhysicalRect::new(0, 0, w, h),
                bgra,
            };
            assert!(rec.push_frame(&frame, 66));
        }

        let mut bytes = Vec::new();
        rec.encode_gif(&mut bytes).unwrap();
        assert!(bytes.starts_with(b"GIF89a"));
        assert_eq!(*bytes.last().unwrap(), 0x3B);
        assert!(bytes.len() > 800);
    }

    #[test]
    fn gif_encodes_only_changed_region() {
        let w = 64u32;
        let h = 48u32;
        let mut rec = GifRecorder::new(w, h, RecordConfig::default());
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for px in bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let frame = CapturedFrame {
            transparent: false,
            bounds: PhysicalRect::new(0, 0, w, h),
            bgra: bgra.clone(),
        };
        assert!(rec.push_frame(&frame, 100));

        // 只把 (10,10)-(13,13) 改成白色。
        let mut changed = bgra.clone();
        for y in 10..14usize {
            for x in 10..14usize {
                let o = (y * w as usize + x) * 4;
                changed[o] = 255;
                changed[o + 1] = 255;
                changed[o + 2] = 255;
            }
        }
        let frame2 = CapturedFrame {
            transparent: false,
            bounds: PhysicalRect::new(0, 0, w, h),
            bgra: changed.clone(),
        };
        assert!(rec.push_frame(&frame2, 100));
        assert_eq!(rec.frames.len(), 2);
        // 第二帧只覆盖变化矩形，而不是整屏（否则 4K 录屏体积救不回来）。
        let delta = &rec.frames[1];
        assert_eq!(
            (delta.left, delta.top, delta.width, delta.height),
            (10, 10, 4, 4)
        );

        // 画面完全没变化：不新增帧，把停留时长并入上一帧。
        let frame3 = CapturedFrame {
            transparent: false,
            bounds: PhysicalRect::new(0, 0, w, h),
            bgra: changed,
        };
        assert!(rec.push_frame(&frame3, 100));
        assert_eq!(rec.frames.len(), 2);
        assert_eq!(rec.frames[1].delay_cs, 20);
    }
}
