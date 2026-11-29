use crate::ffi::decode_emp_inplace;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// Lightweight native Windows WASAPI audio player supporting .mp3, .wav, .flac, .ogg, .m4a,
/// and in-memory legacy .emp streams. Never panics if no audio device is attached.
pub struct AudioPlayer {
    _stream: Option<OutputStream>,
    stream_handle: Option<OutputStreamHandle>,
    sink: Option<Sink>,
    current_path: Option<PathBuf>,
    duration_secs: Option<f32>,
    volume: f32,
    muted: bool,
    paused: bool,
}

impl AudioPlayer {
    pub fn new(volume: f32, muted: bool) -> Self {
        Self {
            _stream: None,
            stream_handle: None,
            sink: None,
            current_path: None,
            duration_secs: None,
            volume: volume.clamp(0.0, 1.0),
            muted,
            paused: false,
        }
    }

    fn ensure_device(&mut self) -> Result<&OutputStreamHandle, String> {
        if self.stream_handle.is_none() {
            let (stream, handle) =
                OutputStream::try_default().map_err(|e| format!("初始化系统音频设备失败: {e}"))?;
            self._stream = Some(stream);
            self.stream_handle = Some(handle);
        }
        self.stream_handle
            .as_ref()
            .ok_or_else(|| "音频输出句柄不可用".to_string())
    }

    pub fn play_file(&mut self, path: &Path) -> Result<Option<f32>, String> {
        let mut bytes = std::fs::read(path).map_err(|e| format!("读取音频文件失败: {e}"))?;
        let is_emp = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("emp"));
        if is_emp {
            decode_emp_inplace(&mut bytes);
        }

        let mp3_fallback_dur = estimate_mp3_duration_secs(&bytes);
        let source = Decoder::new(Cursor::new(bytes))
            .map_err(|e| format!("解码音频失败 ({}): {e}", path.display()))?;
        let duration_secs = source
            .total_duration()
            .map(|d| d.as_secs_f32())
            .filter(|&d| d > 0.5)
            .or(mp3_fallback_dur);

        if let Some(old) = self.sink.take() {
            old.stop();
        }
        let handle = self.ensure_device()?;
        let sink = Sink::try_new(handle).map_err(|e| format!("创建音频播放轨失败: {e}"))?;
        sink.set_volume(if self.muted { 0.0 } else { self.volume });
        sink.append(source);
        if self.paused {
            sink.pause();
        }

        self.sink = Some(sink);
        self.current_path = Some(path.to_path_buf());
        self.duration_secs = duration_secs;
        Ok(duration_secs)
    }

    pub fn restart_current(&mut self) -> bool {
        if let Some(p) = self.current_path.clone() {
            self.play_file(&p).is_ok()
        } else {
            false
        }
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.sink.take() {
            s.stop();
        }
        self.current_path = None;
        self.duration_secs = None;
    }

    pub fn set_volume(&mut self, vol: f32) {
        self.volume = vol.clamp(0.0, 1.0);
        if let Some(s) = &self.sink {
            s.set_volume(if self.muted { 0.0 } else { self.volume });
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(s) = &self.sink {
            s.set_volume(if self.muted { 0.0 } else { self.volume });
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        if let Some(s) = &self.sink {
            if paused {
                s.pause();
            } else {
                s.play();
            }
        }
    }

    pub fn is_finished(&self) -> bool {
        self.sink.as_ref().is_some_and(|s| s.empty())
    }

    pub fn has_track(&self) -> bool {
        self.sink.is_some()
    }

    pub fn position_secs(&self) -> f32 {
        self.sink
            .as_ref()
            .map_or(0.0, |s| s.get_pos().as_secs_f32())
    }

    pub fn duration_secs(&self) -> Option<f32> {
        self.duration_secs
    }

    pub fn current_track_name(&self) -> Option<String> {
        self.current_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    }
}

/// Fast exact MPEG Audio (MP3 CBR & VBR) duration scanner.
/// Walks frame headers after skipping any ID3v2 prefix so tracks without Xing/VBRI headers
/// still get millisecond-accurate duration for UI progress bars & .dsq beat sync.
pub(crate) fn estimate_mp3_duration_secs(bytes: &[u8]) -> Option<f32> {
    if bytes.len() < 16 {
        return None;
    }
    let mut pos = 0usize;
    // Skip ID3v2 header(s) if present
    while pos + 10 <= bytes.len() && &bytes[pos..pos + 3] == b"ID3" {
        let flags = bytes[pos + 5];
        let size = ((bytes[pos + 6] as usize & 0x7F) << 21)
            | ((bytes[pos + 7] as usize & 0x7F) << 14)
            | ((bytes[pos + 8] as usize & 0x7F) << 7)
            | (bytes[pos + 9] as usize & 0x7F);
        let footer = if (flags & 0x10) != 0 { 10 } else { 0 };
        pos = pos.saturating_add(10 + size + footer);
    }

    // Trim trailing ID3v1 tag if present
    let end = if bytes.len() >= 128 && &bytes[bytes.len() - 128..bytes.len() - 125] == b"TAG" {
        bytes.len() - 128
    } else {
        bytes.len()
    };

    // Locate first validated frame sync (must point to a second valid frame header)
    let search_limit = (pos + 65536).min(end);
    let mut start = None;
    let mut i = pos;
    while i + 4 <= search_limit {
        if let Some((flen, _, _)) = parse_mpeg_frame_header(&bytes[i..i + 4]) {
            if i + flen + 4 <= end && parse_mpeg_frame_header(&bytes[i + flen..i + flen + 4]).is_some()
            {
                start = Some(i);
                break;
            }
        }
        i += 1;
    }

    let mut cur = start?;
    let mut total_secs = 0.0_f64;
    let mut frames = 0u32;
    while cur + 4 <= end {
        if let Some((flen, samples, sr)) = parse_mpeg_frame_header(&bytes[cur..cur + 4]) {
            if cur + flen > end {
                break;
            }
            total_secs += samples as f64 / sr as f64;
            frames += 1;
            cur += flen;
        } else {
            // Try tiny resync window in case of padding bytes between frames
            let mut resynced = false;
            let resync_end = (cur + 256).min(end);
            let mut j = cur + 1;
            while j + 4 <= resync_end {
                if let Some((flen, _, _)) = parse_mpeg_frame_header(&bytes[j..j + 4]) {
                    if j + flen + 4 <= end
                        && parse_mpeg_frame_header(&bytes[j + flen..j + flen + 4]).is_some()
                    {
                        cur = j;
                        resynced = true;
                        break;
                    }
                }
                j += 1;
            }
            if !resynced {
                break;
            }
        }
    }

    if frames >= 2 && total_secs > 0.5 {
        Some(total_secs as f32)
    } else {
        None
    }
}

/// Parse 4-byte MPEG audio header -> (frame_len_bytes, samples_per_frame, sample_rate_hz).
fn parse_mpeg_frame_header(h: &[u8]) -> Option<(usize, u32, u32)> {
    if h.len() < 4 || h[0] != 0xFF || (h[1] & 0xE0) != 0xE0 {
        return None;
    }
    let ver = (h[1] >> 3) & 0x03; // 0=MPEG2.5, 1=reserved, 2=MPEG2, 3=MPEG1
    let layer = (h[1] >> 1) & 0x03; // 0=reserved, 1=L3, 2=L2, 3=L1
    let br_idx = ((h[2] >> 4) & 0x0F) as usize;
    let sr_idx = ((h[2] >> 2) & 0x03) as usize;
    let pad = ((h[2] >> 1) & 0x01) as usize;

    if ver == 1 || layer == 0 || br_idx == 0 || br_idx == 15 || sr_idx == 3 {
        return None;
    }

    const SR_MPEG1: [u32; 3] = [44100, 48000, 32000];
    const SR_MPEG2: [u32; 3] = [22050, 24000, 16000];
    const SR_MPEG25: [u32; 3] = [11025, 12000, 8000];
    let sr = match ver {
        3 => SR_MPEG1[sr_idx],
        2 => SR_MPEG2[sr_idx],
        0 => SR_MPEG25[sr_idx],
        _ => return None,
    };

    const BR_V1_L1: [u32; 15] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448];
    const BR_V1_L2: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
    const BR_V1_L3: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const BR_V2_L1: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256];
    const BR_V2_L23: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

    let kbps = match (ver == 3, layer) {
        (true, 3) => BR_V1_L1[br_idx],
        (true, 2) => BR_V1_L2[br_idx],
        (true, 1) => BR_V1_L3[br_idx],
        (false, 3) => BR_V2_L1[br_idx],
        (false, 2 | 1) => BR_V2_L23[br_idx],
        _ => return None,
    };
    let bps = kbps * 1000;

    let samples: u32 = match (ver == 3, layer) {
        (_, 3) => 384,
        (_, 2) => 1152,
        (true, 1) => 1152,
        (false, 1) => 576,
        _ => return None,
    };

    let frame_len = if layer == 3 {
        ((12 * bps / sr) as usize + pad) * 4
    } else {
        ((samples / 8) * bps / sr) as usize + pad
    };

    if frame_len < 4 {
        None
    } else {
        Some((frame_len, samples, sr))
    }
}
