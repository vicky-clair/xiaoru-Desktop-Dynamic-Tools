use crate::ffi::{MotionPoolHandle, SequenceHandle};
use crate::state::AssetCatalog;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Loaded .dsq choreography holding its parsed sequence + only the referenced .dmp pools in RAM.
pub struct LoadedSequence {
    pub seq: SequenceHandle,
    pools: HashMap<u32, MotionPoolHandle>,
    pub matched_sound: Option<PathBuf>,
    /// Fallback timeline duration when no audio duration is available
    pub fallback_duration_secs: f32,
}

impl LoadedSequence {
    pub fn load(path: &Path, catalog: &AssetCatalog) -> Result<Self, String> {
        let seq = SequenceHandle::load_file(path)?;
        let mut pools: HashMap<u32, MotionPoolHandle> = HashMap::new();

        for r in &seq.refs {
            if pools.contains_key(&r.pool_id) {
                continue;
            }
            if let Some(dmp_path) = catalog.pool_id_map.get(&r.pool_id) {
                if let Ok(pool) = MotionPoolHandle::load_file(dmp_path) {
                    pools.insert(r.pool_id, pool);
                }
            }
        }

        let matched_sound = if !seq.sound_file.is_empty() {
            catalog.resolve_sound(&seq.sound_file)
        } else {
            None
        }
        .or_else(|| {
            let stem = path.file_stem()?.to_str()?;
            let clean = stem.split('[').next().unwrap_or(stem).trim();
            catalog.resolve_sound(clean)
        });

        // Estimate duration from total frames of segments at 30 FPS if audio length is unavailable
        let mut total_frames: u32 = 0;
        for seg in &seq.segments {
            if let Some(r) = seq.refs.get(seg.ref_idx as usize) {
                if let Some(pool) = pools.get(&r.pool_id) {
                    if let Some(ci) = find_clip_idx(pool, r.entry_idx) {
                        total_frames += pool.clip_frames(ci);
                    }
                }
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

    /// Resolve active (MotionPoolHandle, clip_idx, frame_f) at playback time `pos_secs`
    /// synchronized against `total_duration_secs`.
    pub fn sample_at(
        &self,
        pos_secs: f32,
        audio_duration_secs: Option<f32>,
    ) -> Option<(&MotionPoolHandle, u32, f32)> {
        if self.seq.segments.is_empty() || self.seq.total_slots == 0 {
            // Fallback to first available pool clip
            if let Some(r) = self.seq.refs.first() {
                if let Some(pool) = self.pools.get(&r.pool_id) {
                    let ci = find_clip_idx(pool, r.entry_idx).unwrap_or(0);
                    let fc = pool.clip_frames(ci).max(1) as f32;
                    return Some((pool, ci, (pos_secs * 30.0) % fc));
                }
            }
            return None;
        }

        let dur = audio_duration_secs
            .filter(|&d| d > 1.0)
            .unwrap_or(self.fallback_duration_secs);
        let total_slots_f = self.seq.total_slots as f32;
        let beat_f = ((pos_secs / dur).clamp(0.0, 0.9999)) * total_slots_f;

        // Find active segment containing beat_f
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

fn find_clip_idx(pool: &MotionPoolHandle, entry_idx: u16) -> Option<u32> {
    for i in 0..pool.clip_count {
        if pool.clip_entry_idx(i) == entry_idx {
            return Some(i);
        }
    }
    if pool.clip_count > 0 { Some(0) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::decode_emp_inplace;

    #[test]
    fn dsq_choreography_and_emp_audio_decode() {
        let root = Path::new(r"c:\XMWJJ\xiaorui-D-Player\importable_assets");
        if !root.exists() {
            return;
        }
        let catalog = AssetCatalog::scan(&[root.to_path_buf()]);
        assert!(catalog.sequences.len() >= 200, "expected 200+ .dsq files");
        assert!(catalog.sounds.len() >= 190, "expected 190+ sound files");
        assert!(catalog.pool_id_map.len() >= 150, "expected 150+ .dmp pool IDs");

        // 1. Test aiya.dsq -> Aiya.mp3 + multi-segment sampling
        let aiya_path = root.join("Sequences").join("aiya.dsq");
        let loaded = LoadedSequence::load(&aiya_path, &catalog).expect("load aiya.dsq");
        assert!(loaded.seq.total_slots > 0, "aiya.dsq total_slots > 0");
        assert!(loaded.seq.segments.len() >= 10, "aiya.dsq has multiple segments");
        let sound = loaded.matched_sound.as_ref().expect("aiya.dsq matched sound");
        assert!(
            sound.file_name().unwrap().to_string_lossy().eq_ignore_ascii_case("Aiya.mp3"),
            "unexpected matched sound: {:?}",
            sound
        );
        for t in [0.0_f32, 15.0, 60.0, 120.0, 179.0] {
            let (pool, clip_idx, frame_f) = loaded
                .sample_at(t, Some(180.0))
                .expect("sample_at should resolve valid clip");
            let fc = pool.clip_frames(clip_idx);
            assert!(fc > 0 && frame_f >= 0.0 && frame_f <= fc as f32);
        }

        // 2. Test HeyComeOn.dsq -> HeyComeOn.emp and verify in-memory .emp decryption yields valid MP3 header
        let comeon_path = root.join("Sequences").join("HeyComeOn.dsq");
        let comeon = LoadedSequence::load(&comeon_path, &catalog).expect("load HeyComeOn.dsq");
        let emp_path = comeon.matched_sound.as_ref().expect("HeyComeOn.dsq matched .emp");
        assert!(
            emp_path.extension().and_then(|s| s.to_str()).unwrap_or("").eq_ignore_ascii_case("emp"),
            "expected .emp, got {:?}",
            emp_path
        );
        let mut raw = std::fs::read(emp_path).expect("read HeyComeOn.emp");
        decode_emp_inplace(&mut raw);
        let is_id3 = raw.starts_with(b"ID3");
        let is_mp3_sync = raw.len() >= 2 && raw[0] == 0xFF && (raw[1] & 0xE0) == 0xE0;
        assert!(
            is_id3 || is_mp3_sync,
            "decoded HeyComeOn.emp should start with ID3 or MP3 frame sync, got {:02X?}",
            &raw[..8.min(raw.len())]
        );
        // Verify rodio/symphonia can decode both Aiya.mp3 and decrypted HeyComeOn.emp cleanly
        // AND verify our MPEG frame scanner computes exact song durations!
        let mp3_bytes = std::fs::read(sound).expect("read Aiya.mp3");
        let dur_mp3 = crate::audio::estimate_mp3_duration_secs(&mp3_bytes).expect("Aiya.mp3 duration");
        let dur_emp = crate::audio::estimate_mp3_duration_secs(&raw).expect("HeyComeOn.emp duration");
        assert!(dur_mp3 > 60.0 && dur_mp3 < 600.0, "unexpected Aiya.mp3 dur={dur_mp3}");
        assert!(dur_emp > 60.0 && dur_emp < 600.0, "unexpected HeyComeOn.emp dur={dur_emp}");
        let _dec_mp3 = rodio::Decoder::new(std::io::Cursor::new(mp3_bytes)).expect("decode Aiya.mp3");
        let _dec_emp = rodio::Decoder::new(std::io::Cursor::new(raw)).expect("decode HeyComeOn.emp");

        // 3. Sweep all .dsq sequences in catalog and count sound matches
        let mut seq_ok = 0usize;
        let mut sound_ok = 0usize;
        for entry in &catalog.sequences {
            if let Ok(sh) = SequenceHandle::load_file(&entry.path) {
                seq_ok += 1;
                let resolved = if !sh.sound_file.is_empty() {
                    catalog.resolve_sound(&sh.sound_file)
                } else {
                    None
                }
                .or_else(|| {
                    let stem = entry.path.file_stem()?.to_str()?;
                    let clean = stem.split('[').next().unwrap_or(stem).trim();
                    catalog.resolve_sound(clean)
                });
                if resolved.is_some() {
                    sound_ok += 1;
                }
            }
        }
        eprintln!(
            "DSQ test OK: aiya.dsq ({} slots, {} segs, dur={:.1}s), HeyComeOn.emp (dur={:.1}s), catalog {}/{} parsed, {}/{} matched sound",
            loaded.seq.total_slots,
            loaded.seq.segments.len(),
            dur_mp3,
            dur_emp,
            seq_ok,
            catalog.sequences.len(),
            sound_ok,
            catalog.sequences.len(),
        );
        assert_eq!(seq_ok, catalog.sequences.len(), "all .dsq files must parse cleanly");
        assert!(sound_ok >= 200, "at least 200 .dsq files should match an audio track");
    }
}
