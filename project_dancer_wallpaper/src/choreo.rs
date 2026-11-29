//! `.dsq` 整曲节拍编舞引擎。
//! 负责按需加载当前曲目引用的 `.dmp` 动作库、自动解析对应配乐文件，
//! 并根据实时音频播放进度与总时长将节拍槽位精准映射为当前动作片段与浮点帧号。

use crate::ffi::{MotionPoolHandle, SequenceHandle};
use crate::state::AssetCatalog;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 已加载到内存的整曲编舞实例（仅持有本曲引用到的 `.dmp` 池，避免占用多余内存）。
pub struct LoadedSequence {
    pub seq: SequenceHandle,
    pools: HashMap<u32, MotionPoolHandle>,
    pub matched_sound: Option<PathBuf>,
    /// 当无配乐或音频时长未知时的兜底时间轴总时长（秒）
    pub fallback_duration_secs: f32,
}

impl LoadedSequence {
    /// 加载指定 `.dsq` 文件，自动从 `catalog` 装载所需 `.dmp` 动作池并匹配原曲音频。
    pub fn load(path: &Path, catalog: &AssetCatalog) -> Result<Self, String> {
        let seq = SequenceHandle::load_file(path)?;
        let mut pools: HashMap<u32, MotionPoolHandle> = HashMap::new();

        for r in &seq.refs {
            if pools.contains_key(&r.pool_id) {
                continue;
            }
            if let Some(dmp_path) = catalog.pool_id_map.get(&r.pool_id)
                && let Ok(pool) = MotionPoolHandle::load_file(dmp_path)
            {
                pools.insert(r.pool_id, pool);
            }
        }

        let matched_sound = resolve_sequence_sound(path, &seq.sound_file, catalog);

        // 按 30 FPS 统计各编舞段落总帧数，作为无音轨时的默认整曲播放时长
        let mut total_frames: u32 = 0;
        for seg in &seq.segments {
            if let Some(r) = seq.refs.get(seg.ref_idx as usize)
                && let Some(pool) = pools.get(&r.pool_id)
                && let Some(ci) = find_clip_idx(pool, r.entry_idx)
            {
                total_frames += pool.clip_frames(ci);
            }
        }
        let fallback_duration_secs = if total_frames > 0 {
            (total_frames as f32 / 30.0).max(4.0)
        } else {
            (seq.total_slots as f32 * 0.5).max(8.0)
        };

        Ok(Self {
            seq,
            pools,
            matched_sound,
            fallback_duration_secs,
        })
    }

    /// 依据当前播放时间 `pos_secs` 与音频总时长 `audio_duration_secs` 进行节拍同步采样，
    /// 返回当前活跃的 `(动作池句柄, 片段索引, 连续浮点帧号)`。
    pub fn sample_at(
        &self,
        pos_secs: f32,
        audio_duration_secs: Option<f32>,
    ) -> Option<(&MotionPoolHandle, u32, f32)> {
        if self.seq.segments.is_empty() || self.seq.total_slots == 0 {
            // 无段落表时退化为循环播放首条引用动作
            if let Some(r) = self.seq.refs.first()
                && let Some(pool) = self.pools.get(&r.pool_id)
            {
                let ci = find_clip_idx(pool, r.entry_idx).unwrap_or(0);
                let fc = pool.clip_frames(ci).max(1) as f32;
                return Some((pool, ci, (pos_secs * 30.0) % fc));
            }
            return None;
        }

        let dur = audio_duration_secs
            .filter(|&d| d > 1.0)
            .unwrap_or(self.fallback_duration_secs);
        let total_slots_f = self.seq.total_slots as f32;
        let beat_f = (pos_secs / dur).clamp(0.0, 0.9999) * total_slots_f;

        // 定位覆盖当前节拍位置 `beat_f` 的编舞段落
        let seg = self
            .seq
            .segments
            .iter()
            .find(|s| {
                let start = s.start_slot as f32;
                let end = (s.start_slot + s.slot_len) as f32;
                beat_f >= start && beat_f < end
            })
            .or_else(|| self.seq.segments.last())?;

        let pref = self
            .seq
            .refs
            .get(seg.ref_idx as usize)
            .or_else(|| self.seq.refs.first())?;
        let pool = self.pools.get(&pref.pool_id)?;
        let clip_idx = find_clip_idx(pool, pref.entry_idx).unwrap_or(0);
        let fc = pool.clip_frames(clip_idx).max(1);

        let local_t = if seg.slot_len > 0 {
            ((beat_f - seg.start_slot as f32) / (seg.slot_len as f32)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let frame_f = local_t * (fc.saturating_sub(1) as f32);
        Some((pool, clip_idx, frame_f))
    }
}

/// 解析 `.dsq` 对应的配乐文件：优先匹配 `"SF"` 块声明的文件名，
/// 若缺失则回退按 `.dsq` 文件主名（去除 `[c]` 等后缀）模糊匹配音轨库。
pub fn resolve_sequence_sound(
    seq_path: &Path,
    sound_file: &str,
    catalog: &AssetCatalog,
) -> Option<PathBuf> {
    if !sound_file.is_empty()
        && let Some(found) = catalog.resolve_sound(sound_file)
    {
        return Some(found);
    }
    let stem = seq_path.file_stem()?.to_str()?;
    let clean = stem.split('[').next().unwrap_or(stem).trim();
    catalog.resolve_sound(clean)
}

/// 在动作池中按逻辑编号 `entry_idx` 查找数组下标；未命中时回退至第 0 段。
fn find_clip_idx(pool: &MotionPoolHandle, entry_idx: u16) -> Option<u32> {
    for i in 0..pool.clip_count {
        if pool.clip_entry_idx(i) == entry_idx {
            return Some(i);
        }
    }
    (pool.clip_count > 0).then_some(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::decode_emp_inplace;

    #[test]
    fn dsq_choreography_and_emp_audio_decode() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("importable_assets");
        if !root.exists() {
            // 无本地可选资产包时优雅跳过集成测试
            return;
        }
        let catalog = AssetCatalog::scan(std::slice::from_ref(&root));
        assert!(catalog.sequences.len() >= 200, "应索引 200+ 个 .dsq 文件");
        assert!(catalog.sounds.len() >= 190, "应索引 190+ 个音频文件");
        assert!(
            catalog.pool_id_map.len() >= 150,
            "应索引 150+ 个 .dmp 动作池"
        );

        // 1. 验证 aiya.dsq -> Aiya.mp3 匹配与多时间点节拍采样
        let aiya_path = root.join("Sequences").join("aiya.dsq");
        let loaded = LoadedSequence::load(&aiya_path, &catalog).expect("加载 aiya.dsq 失败");
        assert!(loaded.seq.total_slots > 0);
        assert!(loaded.seq.segments.len() >= 10);
        let sound = loaded.matched_sound.as_ref().expect("aiya.dsq 应匹配配乐");
        assert!(
            sound
                .file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("Aiya.mp3")
        );
        for t in [0.0_f32, 15.0, 60.0, 120.0, 179.0] {
            let (pool, clip_idx, frame_f) = loaded
                .sample_at(t, Some(180.0))
                .expect("sample_at 应返回有效动作片段");
            let fc = pool.clip_frames(clip_idx);
            assert!(fc > 0 && frame_f >= 0.0 && frame_f <= fc as f32);
        }

        // 2. 验证 HeyComeOn.dsq -> HeyComeOn.emp 解密、MPEG 帧时长扫描及解码器兼容
        let comeon_path = root.join("Sequences").join("HeyComeOn.dsq");
        let comeon = LoadedSequence::load(&comeon_path, &catalog).expect("加载 HeyComeOn.dsq 失败");
        let emp_path = comeon
            .matched_sound
            .as_ref()
            .expect("HeyComeOn.dsq 应匹配 .emp 音频");
        assert!(
            emp_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .eq_ignore_ascii_case("emp")
        );
        let mut raw = std::fs::read(emp_path).expect("读取 HeyComeOn.emp 失败");
        decode_emp_inplace(&mut raw);
        let is_id3 = raw.starts_with(b"ID3");
        let is_mp3_sync = raw.len() >= 2 && raw[0] == 0xFF && (raw[1] & 0xE0) == 0xE0;
        assert!(is_id3 || is_mp3_sync, "解密后的 .emp 应为合法 MP3 流");

        let mp3_bytes = std::fs::read(sound).expect("读取 Aiya.mp3 失败");
        let dur_mp3 =
            crate::audio::estimate_mp3_duration_secs(&mp3_bytes).expect("扫描 Aiya.mp3 时长失败");
        let dur_emp =
            crate::audio::estimate_mp3_duration_secs(&raw).expect("扫描 HeyComeOn.emp 时长失败");
        assert!(dur_mp3 > 60.0 && dur_mp3 < 600.0);
        assert!(dur_emp > 60.0 && dur_emp < 600.0);
        let _dec_mp3 =
            rodio::Decoder::new(std::io::Cursor::new(mp3_bytes)).expect("解码 Aiya.mp3 失败");
        let _dec_emp =
            rodio::Decoder::new(std::io::Cursor::new(raw)).expect("解码 HeyComeOn.emp 失败");

        // 3. 全量扫描全部 .dsq 文件，验证 100% 解析通过
        let mut seq_ok = 0usize;
        let mut sound_ok = 0usize;
        for entry in &catalog.sequences {
            if let Ok(sh) = SequenceHandle::load_file(&entry.path) {
                seq_ok += 1;
                if resolve_sequence_sound(&entry.path, &sh.sound_file, &catalog).is_some() {
                    sound_ok += 1;
                }
            }
        }
        eprintln!(
            "DSQ 验证通过: aiya.dsq ({} slots, {} 段, {:.1}s), HeyComeOn.emp ({:.1}s), 全量 {}/{} 解析成功, {}/{} 匹配音频",
            loaded.seq.total_slots,
            loaded.seq.segments.len(),
            dur_mp3,
            dur_emp,
            seq_ok,
            catalog.sequences.len(),
            sound_ok,
            catalog.sequences.len(),
        );
        assert_eq!(seq_ok, catalog.sequences.len());
        assert!(sound_ok >= 200);
    }
}
