//! `.cfg` 角色组合/编队脚本解析与多角色群舞容器。
//! 支持三类 `.cfg` 资产：
//! 1. 主角 + 舞台海报/背景道具组合（如 `组合.cfg`，自动过滤平面道具面片并加载真正主角）；
//! 2. 单角色多层服饰/配件叠加（如 `ask.cfg`，多份 `.dcz` 叠合在同一位置）；
//! 3. 多人同屏编队伴舞（如 `aa1.cfg`、`big_thinko.cfg`，按毫米偏移排列并自动扩展视口与摄像机距离）。

use crate::ffi::CharacterHandle;
use crate::state::is_likely_prop_dcz;
use std::path::{Path, PathBuf};

/// 单屏群舞最大同时渲染角色数上限（兼顾多人编队观赏性与桌面低硬件占用）。
const MAX_FORMATION_ACTORS: usize = 8;

/// 单个可渲染角色实例（含 Zig 网格句柄、相对编队偏移与局部朝向）。
pub struct ActorInstance {
    pub handle: CharacterHandle,
    /// 相对编队中心的归一化位移（约 1.0 单位 ≈ 1 个人物身高 = 1600 mm）
    pub offset: [f32; 3],
    /// 角色相对编队的局部水平朝向角（度）
    pub yaw_deg: f32,
}

/// 统一承载单人模型（`.dcz`/`.dco`）或多人/多层组合（`.cfg`）的渲染组。
pub struct CharacterGroup {
    pub actors: Vec<ActorInstance>,
    /// 自适应摄像机距离（单人 2.45，多人编队按横向跨度自动拉远）
    pub camera_dist: f32,
    /// 窗口宽度扩展系数（单人 1.0，多人编队最高 2.2 倍以容纳多名舞者）
    pub width_ratio: f32,
    /// 自动跳过的舞台背景板/小道具条目数
    pub skipped_props: usize,
}

impl CharacterGroup {
    /// 从 `.dcz` / `.dco` 或 `.cfg` 文件加载单人或多人组合角色组。
    pub fn load(path: &Path) -> Result<Self, String> {
        let is_cfg = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cfg"));
        if !is_cfg {
            let handle = CharacterHandle::load_file(path)?;
            return Ok(Self {
                actors: vec![ActorInstance {
                    handle,
                    offset: [0.0, 0.0, 0.0],
                    yaw_deg: 0.0,
                }],
                camera_dist: 2.45,
                width_ratio: 1.0,
                skipped_props: 0,
            });
        }

        let entries = parse_cfg_entries(path)?;
        let mut raw_dancers: Vec<(PathBuf, [f32; 3], f32)> = Vec::new();
        let mut skipped_props = 0usize;

        for ent in entries {
            if is_likely_prop_dcz(&ent.model_path) {
                skipped_props += 1;
                continue;
            }
            raw_dancers.push((ent.model_path, ent.pos_mm, ent.yaw_deg));
        }

        if raw_dancers.is_empty() {
            return Err(format!(
                "组合配置 {} 中未找到有效的 3D 人偶模型",
                path.display()
            ));
        }

        // 若超大编队超过上限（如 22 人阵列），优先保留最靠近舞台中心/前排的主角与伴舞
        if raw_dancers.len() > MAX_FORMATION_ACTORS {
            raw_dancers.sort_by(|a, b| {
                let da = a.1[0] * a.1[0] + a.1[2] * a.1[2];
                let db = b.1[0] * b.1[0] + b.1[2] * b.1[2];
                da.total_cmp(&db)
            });
            raw_dancers.truncate(MAX_FORMATION_ACTORS);
        }

        let mut actors = Vec::with_capacity(raw_dancers.len());
        for (mpath, pos_mm, yaw_deg) in raw_dancers {
            if let Ok(handle) = CharacterHandle::load_file(&mpath) {
                // 将毫米级舞台坐标换算为归一化人物身高单位（~1600 mm ≈ 1.0 单位）
                let offset = [pos_mm[0] / 1600.0, pos_mm[1] / 1600.0, pos_mm[2] / 1600.0];
                actors.push(ActorInstance {
                    handle,
                    offset,
                    yaw_deg,
                });
            }
        }

        if actors.is_empty() {
            return Err(format!("加载组合配置 {} 内的模型失败", path.display()));
        }

        // 将整个编队的 X/Z 几何中心对齐到原点，确保群舞始终居中于桌面浮窗
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        let mut min_z = f32::MAX;
        let mut max_z = f32::MIN;
        for a in &actors {
            min_x = min_x.min(a.offset[0]);
            max_x = max_x.max(a.offset[0]);
            min_z = min_z.min(a.offset[2]);
            max_z = max_z.max(a.offset[2]);
        }
        let cx = (min_x + max_x) * 0.5;
        let cz = (min_z + max_z) * 0.5;
        for a in &mut actors {
            a.offset[0] -= cx;
            a.offset[2] -= cz;
        }

        let span_x = (max_x - min_x).max(0.0);
        let span_z = (max_z - min_z).max(0.0);

        // 单人或同位多层服饰（span_x < 0.25）保持标准特写比例；多人编队自动扩宽窗口并拉远镜头
        let (width_ratio, camera_dist) = if span_x < 0.25 && span_z < 0.25 {
            (1.0, 2.45)
        } else {
            let wr = (1.0 + span_x * 0.55).clamp(1.2, 2.1);
            let cd = (2.45 + span_x * 0.58 + span_z * 0.35).clamp(2.6, 5.2);
            (wr, cd)
        };

        Ok(Self {
            actors,
            camera_dist,
            width_ratio,
            skipped_props,
        })
    }

    /// 返回组合内所有角色顶点总数（用于快速判断是否为极小道具模型）。
    pub fn total_vertices(&self) -> usize {
        self.actors.iter().map(|a| a.handle.vertex_count).sum()
    }
}

/// 快速检查 `.cfg` 配置文件是否至少包含 1 个有效人形角色（用于资产目录索引过滤）。
pub fn cfg_has_valid_dancer(path: &Path) -> bool {
    parse_cfg_entries(path)
        .map(|list| list.iter().any(|e| !is_likely_prop_dcz(&e.model_path)))
        .unwrap_or(false)
}

struct CfgRawEntry {
    model_path: PathBuf,
    pos_mm: [f32; 3],
    yaw_deg: f32,
}

/// 解析 `.cfg` 文本格式：每行 `<相对模型路径> [posX posY posZ] [rotY] [danceIdx]`。
fn parse_cfg_entries(cfg_path: &Path) -> Result<Vec<CfgRawEntry>, String> {
    let base_dir = cfg_path
        .parent()
        .ok_or_else(|| "无法获取 .cfg 所在目录".to_string())?;
    let raw_bytes = std::fs::read(cfg_path).map_err(|e| format!("读取 .cfg 文件失败: {e}"))?;
    let text = String::from_utf8_lossy(&raw_bytes);

    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('#')
            || trimmed.starts_with("//")
            || trimmed.starts_with("---")
        {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(raw_ref) = parts.next() else {
            continue;
        };
        let Some(model_path) = resolve_cfg_model_ref(base_dir, raw_ref) else {
            continue;
        };
        let px: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let py: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let pz: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let yaw: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        out.push(CfgRawEntry {
            model_path,
            pos_mm: [px, py, pz],
            yaw_deg: yaw,
        });
    }
    Ok(out)
}

/// 将 `.cfg` 中的无扩展名相对路径（如 `..\red-zela\red-zela`、`.\5\5`）解析为磁盘真实 `.dcz`/`.dco` 文件。
fn resolve_cfg_model_ref(base_dir: &Path, raw_ref: &str) -> Option<PathBuf> {
    let norm = raw_ref.trim().replace('\\', "/");
    if norm.is_empty() {
        return None;
    }
    let candidates = [format!("{norm}.dcz"), format!("{norm}.dco"), norm.clone()];
    for rel in candidates {
        let direct = base_dir.join(&rel);
        if direct.is_file() {
            return Some(std::fs::canonicalize(&direct).unwrap_or(direct));
        }
        if let Some(ci) = resolve_rel_case_insensitive(base_dir, &rel)
            && ci.is_file()
        {
            return Some(std::fs::canonicalize(&ci).unwrap_or(ci));
        }
    }
    None
}

/// 支持 `..` 与大小写无关的逐级相对路径解析。
fn resolve_rel_case_insensitive(base: &Path, rel_slash: &str) -> Option<PathBuf> {
    let mut cur = base.to_path_buf();
    for seg in rel_slash.split('/').filter(|s| !s.is_empty() && *s != ".") {
        if seg == ".." {
            cur = cur.parent()?.to_path_buf();
            continue;
        }
        let next = cur.join(seg);
        if next.exists() {
            cur = next;
            continue;
        }
        let target = seg.to_ascii_lowercase();
        let mut found = None;
        if let Ok(rd) = std::fs::read_dir(&cur) {
            for ent in rd.flatten() {
                if ent.file_name().to_string_lossy().to_ascii_lowercase() == target {
                    found = Some(ent.path());
                    break;
                }
            }
        }
        cur = found?;
    }
    cur.exists().then_some(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_cfg_filters_props_and_detects_valid_dancer() {
        let tmp = std::env::temp_dir().join("xddt_synthetic_cfg_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 200 字节道具模型 (<4KB) 与 5000 字节人偶模型 (>=4KB)
        std::fs::write(tmp.join("poster.dcz"), vec![0u8; 200]).unwrap();
        std::fs::write(tmp.join("hero.dcz"), vec![0u8; 5000]).unwrap();

        let prop_only_cfg = tmp.join("prop_only.cfg");
        std::fs::write(&prop_only_cfg, "poster.dcz 0 0 0\n").unwrap();
        assert!(
            !cfg_has_valid_dancer(&prop_only_cfg),
            "仅包含 <4KB 道具的 .cfg 不应被识别为有效人偶组合"
        );

        let valid_cfg = tmp.join("valid_group.cfg");
        std::fs::write(&valid_cfg, "poster.dcz 0 0 0\nhero.dcz 100 0 0\n").unwrap();
        assert!(
            cfg_has_valid_dancer(&valid_cfg),
            "包含 >=4KB 模型的 .cfg 应被识别为有效人偶组合"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_real_cfg_formations() {
        let chars_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("importable_assets")
            .join("Characters");
        if !chars_root.exists() {
            eprintln!("[skip] parse_real_cfg_formations: importable_assets not present");
            return;
        }

        // 1. 组合.cfg：应跳过全部 160+ 个 poster.dcz 舞台方块，精准解析出主角 red-zela.dcz
        let group_cfg = chars_root.join("组合").join("组合.cfg");
        if group_cfg.exists() {
            let g = CharacterGroup::load(&group_cfg).expect("加载 组合.cfg 失败");
            assert_eq!(g.actors.len(), 1, "组合.cfg 应只保留 1 名真正主角");
            assert!(g.skipped_props >= 100, "应自动跳过大量 poster.dcz 舞台道具");
            assert!(g.actors[0].handle.vertex_count >= 500);
        }

        // 2. aa1.cfg：3 人精灵编队，应全部加载并自动扩展窗口宽比与摄像机距离
        let aa1_cfg = chars_root.join("aa1").join("aa1.cfg");
        if aa1_cfg.exists() {
            let g = CharacterGroup::load(&aa1_cfg).expect("加载 aa1.cfg 失败");
            assert_eq!(g.actors.len(), 3, "aa1.cfg 应加载 3 名精灵舞者");
            assert!(g.width_ratio > 1.2, "多人编队应自动扩宽窗口");
            assert!(g.camera_dist > 2.5, "多人编队应自动拉远镜头");
        }

        // 3. ask.cfg：同位 4 层服饰叠加角色，应保持标准单人视口
        let ask_cfg = chars_root.join("ask").join("ask.cfg");
        if ask_cfg.exists() {
            let g = CharacterGroup::load(&ask_cfg).expect("加载 ask.cfg 失败");
            assert_eq!(g.actors.len(), 4, "ask.cfg 应加载全部 4 层模型");
            assert!((g.width_ratio - 1.0).abs() < 1e-3);
        }
    }
}
