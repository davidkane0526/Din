use std::io;
use std::path::Path;

use din_core::AudioSource;
use din_core::CapturedFrame;
use tracing::warn;
use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::{
    IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType,
    MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL, MFMediaType_Audio,
    MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_H264, MFVideoFormat_NV12,
    MFVideoInterlace_Progressive, MFSTARTUP_NOSOCKET, MF_MT_ALL_SAMPLES_INDEPENDENT,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

use crate::audio::{AudioCapturer, AUDIO_BITS_PER_SAMPLE, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};
use crate::nv12::bgra_to_nv12;

const H264_PROFILE_MAIN: u32 = 77;
const HNS_PER_MS: i64 = 10_000;
const HNS_PER_SEC: i64 = 10_000_000;

#[inline]
const fn pack_u64(high: u32, low: u32) -> u64 {
    ((high as u64) << 32) | (low as u64)
}

/// 基于 Windows 原生 Media Foundation 的 H.264 (+ AAC) MP4 流式录屏编码器（零外部依赖）。
pub struct Mp4Recorder {
    writer: Option<IMFSinkWriter>,
    video_stream: u32,
    audio_stream: Option<u32>,
    audio_capturer: Option<AudioCapturer>,
    width: u32,
    height: u32,
    nv12_buf: Vec<u8>,
    video_pts_hns: i64,
    audio_frames_written: i64,
    frame_count: usize,
    com_initialized: bool,
    mf_started: bool,
}

impl Mp4Recorder {
    pub fn create(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio_source: AudioSource,
    ) -> io::Result<Self> {
        let enc_w = (width & !1).max(2);
        let enc_h = (height & !1).max(2);
        let fps = fps.clamp(5, 60);

        unsafe {
            let com_initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            if let Err(err) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
                if com_initialized {
                    CoUninitialize();
                }
                return Err(io::Error::other(format!("MFStartup failed: {err}")));
            }

            let init = Self::init_writer(path, enc_w, enc_h, fps, audio_source);
            match init {
                Ok((writer, video_stream, audio_stream, audio_capturer)) => Ok(Self {
                    writer: Some(writer),
                    video_stream,
                    audio_stream,
                    audio_capturer,
                    width: enc_w,
                    height: enc_h,
                    nv12_buf: vec![0u8; (enc_w as usize) * (enc_h as usize) * 3 / 2],
                    video_pts_hns: 0,
                    audio_frames_written: 0,
                    frame_count: 0,
                    com_initialized,
                    mf_started: true,
                }),
                Err(err) => {
                    let _ = MFShutdown();
                    if com_initialized {
                        CoUninitialize();
                    }
                    Err(err)
                }
            }
        }
    }

    unsafe fn init_writer(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio_source: AudioSource,
    ) -> io::Result<(IMFSinkWriter, u32, Option<u32>, Option<AudioCapturer>)> {
        let url = HSTRING::from(path.as_os_str());
        // 允许 SinkWriter 选用硬件编码器（Intel QSV / NVENC 均通过 MFT 暴露）。
        // 不设这一位时 MF 会落到软件 H.264 MFT，4K 下单帧约 35 ms，直接吃掉 60 FPS 预算。
        // 硬件 MFT 有最小尺寸限制，小画面（如测试用例）仍走软件路径以免初始化失败。
        let mut attributes = None;
        if width >= 1280 && height >= 720 {
            let _ = MFCreateAttributes(&mut attributes, 1);
            if let Some(attributes) = &attributes {
                let _ = attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            }
        }
        let writer = MFCreateSinkWriterFromURL(&url, None, attributes.as_ref())
            .map_err(|e| io::Error::other(format!("MFCreateSinkWriterFromURL failed: {e}")))?;

        // 1. 视频输出轨（H.264）
        let bitrate =
            ((width as u64 * height as u64 * fps as u64) / 4).clamp(1_500_000, 12_000_000) as u32;
        let out_video = MFCreateMediaType()
            .map_err(|e| io::Error::other(format!("MFCreateMediaType failed: {e}")))?;
        out_video
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .and_then(|_| out_video.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264))
            .and_then(|_| out_video.SetUINT32(&MF_MT_AVG_BITRATE, bitrate))
            .and_then(|_| {
                out_video.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            })
            .and_then(|_| out_video.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height)))
            .and_then(|_| out_video.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1)))
            .and_then(|_| out_video.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1)))
            .and_then(|_| out_video.SetUINT32(&MF_MT_MPEG2_PROFILE, H264_PROFILE_MAIN))
            .map_err(|e| io::Error::other(format!("config H.264 output type failed: {e}")))?;
        let video_stream = writer
            .AddStream(&out_video)
            .map_err(|e| io::Error::other(format!("AddStream(H.264) failed: {e}")))?;

        // 2. 视频输入格式（NV12）
        let in_video = MFCreateMediaType()
            .map_err(|e| io::Error::other(format!("MFCreateMediaType(NV12) failed: {e}")))?;
        in_video
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .and_then(|_| in_video.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12))
            .and_then(|_| {
                in_video.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            })
            .and_then(|_| in_video.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height)))
            .and_then(|_| in_video.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1)))
            .and_then(|_| in_video.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1)))
            .map_err(|e| io::Error::other(format!("config NV12 input type failed: {e}")))?;
        writer
            .SetInputMediaType(video_stream, &in_video, None)
            .map_err(|e| io::Error::other(format!("SetInputMediaType(NV12) failed: {e}")))?;

        // 3. 可选音频轨（AAC 128 kbps / PCM 48kHz 16-bit 双声道）
        let mut audio_stream = None;
        let mut audio_capturer = None;
        if audio_source != AudioSource::None {
            if let Some(cap) = AudioCapturer::start(audio_source) {
                match Self::attach_audio_stream(&writer) {
                    Ok(idx) => {
                        audio_stream = Some(idx);
                        audio_capturer = Some(cap);
                    }
                    Err(err) => {
                        warn!("failed to attach AAC audio stream, continuing video-only: {err}");
                        cap.stop();
                    }
                }
            } else {
                warn!(
                    ?audio_source,
                    "no audio capture device ready, continuing video-only"
                );
            }
        }

        writer
            .BeginWriting()
            .map_err(|e| io::Error::other(format!("BeginWriting failed: {e}")))?;

        Ok((writer, video_stream, audio_stream, audio_capturer))
    }

    unsafe fn attach_audio_stream(writer: &IMFSinkWriter) -> windows::core::Result<u32> {
        let block_align = (AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8)) as u32;
        let out_audio = MFCreateMediaType()?;
        out_audio.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        out_audio.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        out_audio.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32)?;
        out_audio.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)?;
        out_audio.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32)?;
        out_audio.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16_000)?;
        let stream_idx = writer.AddStream(&out_audio)?;

        let in_audio = MFCreateMediaType()?;
        in_audio.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        in_audio.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        in_audio.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32)?;
        in_audio.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)?;
        in_audio.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32)?;
        in_audio.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align)?;
        in_audio.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            AUDIO_SAMPLE_RATE * block_align,
        )?;
        in_audio.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        writer.SetInputMediaType(stream_idx, &in_audio, None)?;
        Ok(stream_idx)
    }

    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    pub fn has_audio(&self) -> bool {
        self.audio_stream.is_some()
    }

    pub fn set_paused(&self, paused: bool) {
        if let Some(cap) = &self.audio_capturer {
            cap.set_paused(paused);
        }
    }

    pub fn push_frame(&mut self, frame: &CapturedFrame, duration_ms: u32) -> io::Result<()> {
        let Some(writer) = &self.writer else {
            return Err(io::Error::other("MP4 writer already finalized"));
        };
        bgra_to_nv12(
            &frame.bgra,
            frame.width() as usize,
            frame.height() as usize,
            self.width as usize,
            self.height as usize,
            &mut self.nv12_buf,
        );

        let dur_hns = (duration_ms.clamp(10, 1000) as i64) * HNS_PER_MS;
        unsafe {
            write_mf_buffer(
                writer,
                self.video_stream,
                &self.nv12_buf,
                self.video_pts_hns,
                dur_hns,
            )?;
        }
        self.video_pts_hns += dur_hns;
        self.frame_count += 1;

        self.flush_audio_samples()?;
        Ok(())
    }

    fn flush_audio_samples(&mut self) -> io::Result<()> {
        let (Some(writer), Some(stream_idx), Some(cap)) =
            (&self.writer, self.audio_stream, &self.audio_capturer)
        else {
            return Ok(());
        };
        let pcm_bytes = cap.drain_pcm_bytes();
        if pcm_bytes.is_empty() {
            return Ok(());
        }
        let bytes_per_frame = (AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8)) as i64;
        let frames = pcm_bytes.len() as i64 / bytes_per_frame;
        if frames <= 0 {
            return Ok(());
        }
        let pts_hns = self.audio_frames_written * HNS_PER_SEC / AUDIO_SAMPLE_RATE as i64;
        let dur_hns = frames * HNS_PER_SEC / AUDIO_SAMPLE_RATE as i64;
        unsafe {
            write_mf_buffer(writer, stream_idx, &pcm_bytes, pts_hns, dur_hns)?;
        }
        self.audio_frames_written += frames;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<()> {
        if let Some(cap) = self.audio_capturer.take() {
            // 先排空尾包再停采集线程
            let remaining = cap.drain_pcm_bytes();
            cap.stop();
            if !remaining.is_empty() {
                if let (Some(writer), Some(stream_idx)) = (&self.writer, self.audio_stream) {
                    let bytes_per_frame = (AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8)) as i64;
                    let frames = remaining.len() as i64 / bytes_per_frame;
                    if frames > 0 {
                        let pts_hns =
                            self.audio_frames_written * HNS_PER_SEC / AUDIO_SAMPLE_RATE as i64;
                        let dur_hns = frames * HNS_PER_SEC / AUDIO_SAMPLE_RATE as i64;
                        let _ = unsafe {
                            write_mf_buffer(writer, stream_idx, &remaining, pts_hns, dur_hns)
                        };
                    }
                }
            }
        }
        if let Some(writer) = self.writer.take() {
            unsafe {
                writer
                    .Finalize()
                    .map_err(|e| io::Error::other(format!("MP4 Finalize failed: {e}")))?;
            }
        }
        Ok(())
    }
}

impl Drop for Mp4Recorder {
    fn drop(&mut self) {
        self.audio_capturer.take();
        self.writer.take();
        unsafe {
            if self.mf_started {
                let _ = MFShutdown();
                self.mf_started = false;
            }
            if self.com_initialized {
                CoUninitialize();
                self.com_initialized = false;
            }
        }
    }
}

unsafe fn write_mf_buffer(
    writer: &IMFSinkWriter,
    stream_idx: u32,
    data: &[u8],
    pts_hns: i64,
    dur_hns: i64,
) -> io::Result<()> {
    let buffer = MFCreateMemoryBuffer(data.len() as u32)
        .map_err(|e| io::Error::other(format!("MFCreateMemoryBuffer failed: {e}")))?;
    let mut dst_ptr: *mut u8 = std::ptr::null_mut();
    buffer
        .Lock(&mut dst_ptr, None, None)
        .map_err(|e| io::Error::other(format!("IMFMediaBuffer::Lock failed: {e}")))?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), dst_ptr, data.len());
    buffer
        .Unlock()
        .map_err(|e| io::Error::other(format!("IMFMediaBuffer::Unlock failed: {e}")))?;
    buffer
        .SetCurrentLength(data.len() as u32)
        .map_err(|e| io::Error::other(format!("SetCurrentLength failed: {e}")))?;

    let sample =
        MFCreateSample().map_err(|e| io::Error::other(format!("MFCreateSample failed: {e}")))?;
    sample
        .AddBuffer(&buffer)
        .map_err(|e| io::Error::other(format!("AddBuffer failed: {e}")))?;
    sample
        .SetSampleTime(pts_hns)
        .map_err(|e| io::Error::other(format!("SetSampleTime failed: {e}")))?;
    sample
        .SetSampleDuration(dur_hns)
        .map_err(|e| io::Error::other(format!("SetSampleDuration failed: {e}")))?;

    writer
        .WriteSample(stream_idx, &sample)
        .map_err(|e| io::Error::other(format!("WriteSample failed: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use din_core::PhysicalRect;

    #[test]
    fn encodes_valid_mp4_file_via_media_foundation() {
        let tmp = std::env::temp_dir().join("din_test_mf_h264.mp4");
        let _ = std::fs::remove_file(&tmp);
        let mut rec = Mp4Recorder::create(&tmp, 64, 48, 15, AudioSource::None).unwrap();
        let frame =
            CapturedFrame::new(PhysicalRect::new(0, 0, 64, 48), vec![0x60; 64 * 48 * 4]).unwrap();
        for _ in 0..3 {
            rec.push_frame(&frame, 66).unwrap();
        }
        assert_eq!(rec.frame_count(), 3);
        rec.finish().unwrap();

        let bytes = std::fs::read(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert!(bytes.len() > 64);
        assert_eq!(&bytes[4..8], b"ftyp");
    }
}
