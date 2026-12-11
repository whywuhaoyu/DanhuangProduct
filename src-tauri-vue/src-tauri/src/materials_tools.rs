//! 本地素材候选与人工确认。票据不返回源路径，确认前不修改宠物登记。
use crate::commands::AppState;
use crate::content;
use crate::models::{AssetImportRequest, CommandError, ImportedAsset, PetEntryFile, PetSetupStatus};
use crate::runtime::{atlas_action, RuntimeStore, CELL_HEIGHT, CELL_WIDTH};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{imageops, DynamicImage, ImageFormat, ImageReader, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

const FILE_LIMIT: usize = 15 * 1024 * 1024;
const PIXEL_LIMIT: u64 = 20_000_000;
const MEMORY_LIMIT: usize = 256 * 1024 * 1024;
const MAX_BATCH: usize = 8;
const LIFETIME: Duration = Duration::from_secs(1800);
const QUALITY_BASIC_ACTIONS: [&str; 5] = ["idle", "running-right", "running-left", "waving", "jumping"];
pub(crate) const CYAN_REVIEW_WARNING: &str = "已尝试移除与画面边缘相连的青色背景；请逐帧检查残留背景及贴边的青色细节。";
const IDENTICAL_FRAMES_WARNING: &str = "所有帧完全相同，当前只是静止图，不能据此认定动作自然；请检查原图或重新生成有变化的动作。";
static TICKETS: OnceLock<Mutex<HashMap<String, Ticket>>> = OnceLock::new();
type CommandResult<T> = Result<T, CommandError>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct ChromaKeyOptions {
    pub enabled: bool,
    pub tolerance: f32,
    pub despill: bool,
    pub feather: bool,
    pub clear_enclosed_holes: bool,
    pub target_rgb: Option<[u8; 3]>,
}

impl Default for ChromaKeyOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            tolerance: 0.28,
            despill: true,
            feather: true,
            clear_enclosed_holes: false,
            target_rgb: None,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ActionNormalizeOptions {
    pub chroma: Option<ChromaKeyOptions>,
    pub upscale_small: bool,
    pub frame_count: Option<u32>,
    pub frame_offsets: Vec<[i32; 2]>,
}

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let h = if delta <= 1e-6 {
        0.0
    } else if (max - rf).abs() <= 1e-6 {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max - gf).abs() <= 1e-6 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h, s, max)
}

fn chroma_distance(pixel: [u8; 4], target: [u8; 3]) -> f32 {
    if pixel[3] == 0 {
        return 1.0;
    }
    let (h1, s1, v1) = rgb_to_hsv(pixel[0], pixel[1], pixel[2]);
    let (h2, s2, v2) = rgb_to_hsv(target[0], target[1], target[2]);
    let dr = (pixel[0] as f32 - target[0] as f32) / 255.0;
    let dg = (pixel[1] as f32 - target[1] as f32) / 255.0;
    let db = (pixel[2] as f32 - target[2] as f32) / 255.0;
    let rgb_dist = (dr * dr * 0.30 + dg * dg * 0.45 + db * db * 0.25).sqrt();
    if s2 < 0.12 {
        return rgb_dist;
    }
    let mut dh = (h1 - h2).abs();
    if dh > 180.0 {
        dh = 360.0 - dh;
    }
    let hue_norm = dh / 60.0;
    let sat_penalty = (s2 - s1).max(0.0) * 1.4;
    let val_penalty = (v2 - v1).abs() * 0.35;
    (hue_norm * 0.45 + sat_penalty * 0.45 + val_penalty * 0.10).max(rgb_dist * 0.65)
}

fn is_chroma_match(pixel: [u8; 4], target: [u8; 3], tolerance: f32, default_cyan: bool) -> bool {
    if pixel[3] == 0 {
        return false;
    }
    if default_cyan && pixel[0] < 90 && pixel[1] > 180 && pixel[2] > 180 {
        return true;
    }
    chroma_distance(pixel, target) <= tolerance
}

fn despill_edge_pixel(pixel: &mut [u8; 4], target: [u8; 3], default_cyan: bool) {
    if pixel[3] == 0 {
        return;
    }
    let [r, g, b, _] = *pixel;
    if default_cyan || (target[1] > 180 && target[2] > 180 && target[0] < 100) {
        // 去除青色溢色：当绿/蓝显著高于红且位于边缘时，压缩多余青色分量并保持自然明度
        let limit = r.saturating_add(48);
        if g > limit && b > limit {
            let excess = g.min(b).saturating_sub(limit);
            pixel[1] = g.saturating_sub(excess * 3 / 4);
            pixel[2] = b.saturating_sub(excess * 3 / 4);
        }
    } else if target[1] > 170 && target[0] < 110 && target[2] < 110 {
        // 绿幕去溢色
        let rb_max = r.max(b).saturating_add(24);
        if g > rb_max {
            pixel[1] = g.saturating_sub((g - rb_max) * 3 / 4);
        }
    }
}

/// 现代 HSV/色距背景抠图 + Chroma Despill 去溢色 + 柔边羽化 + 可选封闭孔洞清除。
pub(crate) fn remove_chroma_key_background(
    image: &mut RgbaImage,
    options: &ChromaKeyOptions,
) -> Result<(), String> {
    if !options.enabled {
        return Ok(());
    }
    const MAX_PENDING_RUNS: usize = 1_000_000;
    let tolerance = options.tolerance.clamp(0.05, 0.65);
    let default_cyan = options.target_rgb.is_none();
    let target = options.target_rgb.unwrap_or([0, 255, 255]);
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Ok(());
    }
    let mut cleared = vec![false; (width as usize).saturating_mul(height as usize)];

    let clear_component = |img: &mut RgbaImage,
                           cleared_mask: &mut [bool],
                           start_x: u32,
                           start_y: u32,
                           tol: f32|
     -> Result<(), String> {
        let matched = |im: &RgbaImage, x: u32, y: u32| -> bool {
            is_chroma_match(im.get_pixel(x, y).0, target, tol, default_cyan)
        };
        if !matched(img, start_x, start_y) {
            return Ok(());
        }
        let mut pending = vec![(start_x, start_y)];
        while let Some((x, y)) = pending.pop() {
            if !matched(img, x, y) {
                continue;
            }
            let mut left = x;
            while left > 0 && matched(img, left - 1, y) {
                left -= 1;
            }
            let mut right = x;
            while right + 1 < width && matched(img, right + 1, y) {
                right += 1;
            }
            for col in left..=right {
                img.get_pixel_mut(col, y).0[3] = 0;
                cleared_mask[(y * width + col) as usize] = true;
            }
            for neighbor in [y.checked_sub(1), (y + 1 < height).then_some(y + 1)]
                .into_iter()
                .flatten()
            {
                let mut in_run = false;
                for col in left..=right {
                    let hit = matched(img, col, neighbor);
                    if hit && !in_run {
                        if pending.len() >= MAX_PENDING_RUNS {
                            return Err("背景区域过于复杂，请调低容差或先手动处理图片".to_string());
                        }
                        pending.push((col, neighbor));
                    }
                    in_run = hit;
                }
            }
        }
        Ok(())
    };

    for x in 0..width {
        clear_component(image, &mut cleared, x, 0, tolerance)?;
        if height > 1 {
            clear_component(image, &mut cleared, x, height - 1, tolerance)?;
        }
    }
    for y in 1..height.saturating_sub(1) {
        clear_component(image, &mut cleared, 0, y, tolerance)?;
        if width > 1 {
            clear_component(image, &mut cleared, width - 1, y, tolerance)?;
        }
    }

    if options.clear_enclosed_holes {
        // 对被角色手臂/腿围住的强底色封闭空洞执行安全清除（使用更严格阈值防误伤主体内色块）
        let hole_tol = (tolerance * 0.72).max(0.08);
        for y in 1..height.saturating_sub(1) {
            for x in 1..width.saturating_sub(1) {
                if is_chroma_match(image.get_pixel(x, y).0, target, hole_tol, default_cyan) {
                    clear_component(image, &mut cleared, x, y, hole_tol)?;
                }
            }
        }
    }

    if options.despill || options.feather {
        let feather_hi = (tolerance * 1.45).min(0.85);
        for y in 0..height {
            for x in 0..width {
                let px = image.get_pixel(x, y).0;
                if px[3] == 0 {
                    continue;
                }
                let touches_cleared = [
                    (x.checked_sub(1), Some(y)),
                    ((x + 1 < width).then_some(x + 1), Some(y)),
                    (Some(x), y.checked_sub(1)),
                    (Some(x), (y + 1 < height).then_some(y + 1)),
                ]
                .into_iter()
                .any(|(nx, ny)| match (nx, ny) {
                    (Some(cx), Some(cy)) => cleared[(cy * width + cx) as usize],
                    _ => false,
                });
                if !touches_cleared {
                    continue;
                }
                let mut updated = px;
                if options.feather {
                    let dist = chroma_distance(updated, target);
                    if dist < feather_hi {
                        let ratio = ((dist - tolerance) / (feather_hi - tolerance).max(0.01))
                            .clamp(0.0, 1.0);
                        updated[3] = ((updated[3] as f32) * ratio).round() as u8;
                    }
                }
                if options.despill && updated[3] > 0 {
                    despill_edge_pixel(&mut updated, target, default_cyan);
                }
                image.get_pixel_mut(x, y).0 = updated;
            }
        }
    }

    Ok(())
}

#[derive(Clone, Serialize)]
pub struct MaterialCandidate {
    pub ticket_id: String,
    pub file_name: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_label: Option<String>,
    pub width: u32,
    pub height: u32,
    pub preview_url: String,
    pub warnings: Vec<String>,
    pub normalized: bool,
    pub frames: usize,
}

#[derive(Serialize)]
pub struct FramePreview {
    pub index: usize,
    pub data_url: String,
    pub width: u32,
    pub height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<u32>,
}

#[derive(Serialize)]
pub struct NormalizationPreview {
    pub candidate: MaterialCandidate,
    pub frames: Vec<FramePreview>,
    pub warnings: Vec<String>,
}

#[derive(Serialize)]
pub struct MaterialFailure {
    pub ticket_id: String,
    pub message: String,
}

#[derive(Serialize)]
pub struct CommitResult {
    pub imported: Vec<ImportedAsset>,
    pub failures: Vec<MaterialFailure>,
}

#[derive(Serialize)]
pub struct ContactGroup {
    pub action_id: String,
    pub label: String,
    pub frames: Vec<FramePreview>,
}

#[derive(Serialize)]
pub struct ContactSheet {
    pub groups: Vec<ContactGroup>,
    pub warnings: Vec<String>,
}

#[derive(Serialize)]
pub struct ExportResult {
    pub saved: bool,
}

struct Ticket {
    request: AssetImportRequest,
    root: PathBuf,
    family_hash: [u8; 32],
    source: PathBuf,
    source_hash: [u8; 32],
    image: RgbaImage,
    prepared: Option<RgbaImage>,
    public: MaterialCandidate,
    expires: Instant,
}

fn tickets() -> &'static Mutex<HashMap<String, Ticket>> {
    TICKETS.get_or_init(|| Mutex::new(HashMap::new()))
}
fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
fn canonical_root(store: &RuntimeStore) -> Result<PathBuf, String> {
    store
        .root()
        .canonicalize()
        .map_err(|_| "运行目录不可用".to_string())
}
fn family_hash(store: &RuntimeStore) -> Result<[u8; 32], String> {
    Ok(digest(&read_limited(
        &store.root().join("pet-family.json"),
    )?))
}
fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|_| "无法读取所选文件，请重新选择".to_string())?;
    let metadata = file
        .metadata()
        .map_err(|_| "无法检查所选文件".to_string())?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > FILE_LIMIT as u64 {
        return Err("文件必须是 1 B 到 15 MB 的普通图片文件".to_string());
    }
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取文件没有完成".to_string())?;
    if bytes.len() > FILE_LIMIT {
        return Err("文件已超过 15 MB，请重新选择".to_string());
    }
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<RgbaImage, String> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "无法识别图片格式".to_string())?;
    let format = reader
        .format()
        .ok_or_else(|| "无法识别图片格式".to_string())?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err("请选择 PNG、WebP 或 JPEG 图片".to_string());
    }
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| "无法读取图片尺寸".to_string())?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > PIXEL_LIMIT {
        return Err("图片尺寸超过 2000 万像素上限".to_string());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map(|image| image.to_rgba8())
        .map_err(|_| "图片内容无法解析".to_string())
}

fn png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut output = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image.clone())
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|_| "无法生成图片预览".to_string())?;
    Ok(output.into_inner())
}

fn data_url(image: &RgbaImage, thumbnail: bool) -> Result<String, String> {
    let small;
    let image = if thumbnail && (image.width() > 1024 || image.height() > 640) {
        small = imageops::thumbnail(image, 1024, 640);
        &small
    } else {
        image
    };
    Ok(format!(
        "data:image/png;base64,{}",
        BASE64.encode(png(image)?)
    ))
}

fn expected_frames(request: &AssetImportRequest, image: &RgbaImage) -> usize {
    if request.kind != "action" {
        return 1;
    }
    atlas_action(request.action_id.as_deref().unwrap_or_default())
        .map(|(_, durations)| durations.len())
        .unwrap_or_else(|| {
            ((image.width() as f64 / image.height() as f64)
                / (CELL_WIDTH as f64 / CELL_HEIGHT as f64))
                .round()
                .clamp(1.0, 8.0) as usize
        })
}

fn validate_request(store: &RuntimeStore, request: &AssetImportRequest) -> Result<(), String> {
    store.pet_entry(&request.pet_id)?;
    if !matches!(request.kind.as_str(), "identity" | "reference" | "action") {
        return Err("素材候选仅支持主形象、参考图和动作".to_string());
    }
    if request.kind == "action" {
        let id = request.action_id.as_deref().unwrap_or_default();
        if id.is_empty()
            || id.len() > 80
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_:".contains(c))
        {
            return Err("请先选择有效的动作标识".to_string());
        }
    }
    Ok(())
}

fn validate_ticket(store: &RuntimeStore, ticket: &Ticket) -> Result<(), String> {
    if ticket.expires <= Instant::now() {
        return Err("候选已过期，请重新选择图片".to_string());
    }
    if ticket.root != canonical_root(store)? {
        return Err("运行目录已切换，请重新选择图片".to_string());
    }
    validate_request(store, &ticket.request)?;
    if ticket.family_hash != family_hash(store)? {
        return Err("宠物资料或素材登记已变化，请重新选择图片并核对".to_string());
    }
    Ok(())
}

pub(crate) fn prepare(
    store: &RuntimeStore,
    request: AssetImportRequest,
    paths: Vec<PathBuf>,
) -> Result<Vec<MaterialCandidate>, String> {
    validate_request(store, &request)?;
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    if paths.len() > MAX_BATCH || (request.kind != "reference" && paths.len() != 1) {
        return Err("主形象或动作一次选择 1 张，参考图一次最多选择 8 张".to_string());
    }
    let root = canonical_root(store)?;
    let version = family_hash(store)?;
    let mut pending = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        if !path.is_absolute() {
            return Err("请选择本机图片文件".to_string());
        }
        let source = path
            .canonicalize()
            .map_err(|_| "图片已不存在，请重新选择".to_string())?;
        if !seen.insert(source.clone()) {
            continue;
        }
        let bytes = read_limited(&source)?;
        let image = decode(&bytes)?;
        let frames = expected_frames(&request, &image);
        let mut warnings = Vec::new();
        if request.kind == "action"
            && (image.width() != CELL_WIDTH as u32 * frames as u32
                || image.height() != CELL_HEIGHT as u32)
        {
            warnings.push(format!(
                "原图尚不是 {frames} 帧标准动作条，请先预览规范化结果。"
            ));
        }
        if matches!(request.kind.as_str(), "action" | "identity")
            && image.pixels().all(|pixel| pixel.0[3] == 255)
        {
            warnings.push(
                "图片没有透明区域，背景会原样保留；去青色仅在规范化时由你明确选择。".to_string(),
            );
        }
        if request.kind == "action" && image.width() == (CELL_WIDTH * frames) as u32
            && image.height() == CELL_HEIGHT as u32 {
            warnings.extend(imported_action_quality_warnings(store, &request, &image, frames));
        }
        let public = MaterialCandidate {
            ticket_id: Uuid::new_v4().simple().to_string(),
            file_name: source
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("图片")
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect(),
            kind: request.kind.clone(),
            action_id: request.action_id.clone(),
            action_label: request.action_label.clone(),
            width: image.width(),
            height: image.height(),
            preview_url: data_url(&image, true)?,
            warnings,
            normalized: false,
            frames,
        };
        pending.push(Ticket {
            request: request.clone(),
            root: root.clone(),
            family_hash: version,
            source,
            source_hash: digest(&bytes),
            image,
            prepared: None,
            public,
            expires: Instant::now() + LIFETIME,
        });
    }
    let mut registry = tickets()
        .lock()
        .map_err(|_| "素材候选暂时不可用".to_string())?;
    let now = Instant::now();
    registry.retain(|_, ticket| {
        ticket.expires > now
            || (ticket.root != root && ticket.expires + Duration::from_secs(30) > now)
    });
    let used = registry
        .values()
        .chain(pending.iter())
        .map(|ticket| {
            ticket.image.as_raw().len()
                + ticket
                    .prepared
                    .as_ref()
                    .map(|image| image.as_raw().len())
                    .unwrap_or(0)
        })
        .sum::<usize>();
    if used > MEMORY_LIMIT || registry.len() + pending.len() > 24 {
        return Err("待处理素材过多，请先确认或关闭现有候选再选择".to_string());
    }
    let result = pending.iter().map(|ticket| ticket.public.clone()).collect();
    for ticket in pending {
        registry.insert(ticket.public.ticket_id.clone(), ticket);
    }
    Ok(result)
}

fn alpha_bbox(image: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top, mut right, mut bottom) = (image.width(), image.height(), 0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        // 极低透明度散点不可作为角色边界，否则会把完整主体缩成一小块。
        if pixel.0[3] >= 8 {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    (left < right && top < bottom).then(|| (left, top, right - left, bottom - top))
}

#[derive(Clone, Debug)]
struct FrameMetrics {
    area: u32,
    bottom: Option<u32>,
    components: Vec<usize>,
}

fn median(values: impl Iterator<Item = u32>) -> f64 {
    let mut values: Vec<_> = values.collect();
    values.sort_unstable();
    let middle = values.len() / 2;
    if values.is_empty() {
        0.0
    } else if values.len() % 2 == 0 {
        (values[middle - 1] as f64 + values[middle] as f64) / 2.0
    } else {
        values[middle] as f64
    }
}

// 与 Tk 一致：alpha > 20、四邻域、至少 16 像素；不把斜接触或半透明噪点连在一起。
fn alpha_components(image: &RgbaImage) -> Vec<usize> {
    let width = image.width() as usize;
    let height = image.height() as usize;
    let mut seen = vec![false; width * height];
    let mut components = Vec::new();
    for start in 0..seen.len() {
        if seen[start] || image.as_raw()[start * 4 + 3] <= 20 { continue; }
        let mut stack = vec![start];
        seen[start] = true;
        let mut count = 0;
        while let Some(index) = stack.pop() {
            count += 1;
            let (x, y) = (index % width, index / width);
            let neighbors = [
                (x > 0).then(|| index - 1), (x + 1 < width).then(|| index + 1),
                (y > 0).then(|| index - width), (y + 1 < height).then(|| index + width),
            ];
            for next in neighbors.into_iter().flatten() {
                if !seen[next] && image.as_raw()[next * 4 + 3] > 20 {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        if count >= 16 { components.push(count); }
    }
    components.sort_unstable_by(|a, b| b.cmp(a));
    components
}

fn frame_metrics(image: &RgbaImage, inspect_components: bool) -> FrameMetrics {
    let bbox = alpha_bbox(image);
    FrameMetrics {
        area: bbox.map(|(_, _, w, h)| w * h).unwrap_or(0),
        bottom: bbox.map(|(_, y, _, h)| y + h),
        components: if inspect_components { alpha_components(image) } else { Vec::new() },
    }
}

fn strip_metrics(image: &RgbaImage, row: usize, count: usize) -> Option<Vec<FrameMetrics>> {
    if !(1..=16).contains(&count) || image.width() < (CELL_WIDTH * count) as u32
        || image.height() < (CELL_HEIGHT * (row + 1)) as u32 { return None; }
    Some((0..count).map(|index| {
        frame_metrics(&imageops::crop_imm(image, (index * CELL_WIDTH) as u32,
            (row * CELL_HEIGHT) as u32, CELL_WIDTH as u32, CELL_HEIGHT as u32).to_image(), true)
    }).collect())
}

fn chase_like(action_id: &str, label: &str) -> bool {
    action_id.eq_ignore_ascii_case("chase-butterfly") || label.contains("蝴蝶")
}

fn action_quality_warnings(
    metrics: &[FrameMetrics], action_id: &str, label: &str,
    reference: Option<&[FrameMetrics]>, standard_cells: bool,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let area = median(metrics.iter().map(|frame| frame.area).filter(|area| *area > 0));
    if area > 0.0 && metrics.iter().filter(|frame| frame.area > 0)
        .any(|frame| (frame.area as f64) * 100.0 < area * 55.0 || frame.area as f64 * 100.0 > area * 180.0) {
        warnings.push("动作条里部分帧体积差异较大，建议确认没有变小、重影或跨格。".to_string());
    }
    // 10/16/40 为 Tk 的 192×208 像素阈值，不能直接套到任意分辨率的原分格。
    if !standard_cells { return warnings; }
    let chase = chase_like(action_id, label);
    let bottoms: Vec<_> = metrics.iter().filter_map(|frame| frame.bottom).collect();
    if (chase || matches!(action_id, "running" | "running-left" | "running-right"))
        && bottoms.iter().max().zip(bottoms.iter().min()).is_some_and(|(max, min)| max - min > 10) {
        warnings.push("跑动类动作的脚底基线抖动偏大，播放时会像上下跳或漂浮。".to_string());
    }
    if chase {
        warnings.extend(chase_blocking_warnings(metrics, reference));
    }
    warnings
}

fn chase_blocking_warnings(metrics: &[FrameMetrics], reference: Option<&[FrameMetrics]>) -> Vec<String> {
    let mut warnings = Vec::new();
        let detached = metrics.iter().filter(|frame| frame.components.iter().skip(1).any(|pixels| *pixels >= 40)).count();
        if detached >= 2.max(metrics.len() / 3) {
            warnings.push("追蝴蝶动作条只应该画宠物本体，不要把蝴蝶、碎片、速度线或装饰画进每帧；程序会单独显示蝴蝶。".to_string());
        }
        if let Some(reference) = reference {
            let reference_bottom = median(reference.iter().filter_map(|frame| frame.bottom));
            let bottom = median(metrics.iter().filter_map(|frame| frame.bottom));
            let area = median(metrics.iter().map(|frame| frame.area).filter(|area| *area > 0));
            let reference_area = median(reference.iter().map(|frame| frame.area).filter(|area| *area > 0));
            if reference_bottom > 0.0 && bottom > 0.0 && bottom < reference_bottom - 16.0 {
                warnings.push("追蝴蝶动作的脚底基线明显高于正常跑步行，播放时会像悬空；请按正常跑步基线重做。".to_string());
            }
            if reference_area > 0.0 && area > 0.0 && area * 100.0 < reference_area * 82.0 {
                warnings.push("追蝴蝶动作的视觉体积小于当前跑步行，播放时会忽大忽小；请保持和主像素图、跑步行同体量。".to_string());
            }
        }
    warnings
}

fn basic_area_warning(metrics: &[FrameMetrics]) -> Option<String> {
    let mut areas: Vec<_> = metrics.iter().map(|frame| frame.area).filter(|area| *area > 0).collect();
    areas.sort_unstable();
    // Tk 整图校验用上中位数；单动作校验的偶数中位数则取平均，二者保持原语义。
    let middle = *areas.get(areas.len() / 2)? as f64;
    areas.iter().any(|area| (*area as f64) * 100.0 < middle * 45.0 || *area as f64 * 100.0 > middle * 240.0)
        .then(|| "基础图集部分帧视觉体积差异较大，建议打开动作联系表人工检查。".to_string())
}

fn registered_action_metrics(store: &RuntimeStore, pet_id: &str, action_id: &str) -> Result<Option<Vec<FrameMetrics>>, String> {
    let pet = store.pet_entry(pet_id)?;
    let (path, row, count) = if pet.status == "draft" {
        if pet.draft_action_exclusions.iter().any(|id| id == action_id) { return Ok(None); }
        let Some(path) = content::basic_action_path(pet_id, action_id) else { return Ok(None); };
        if !store.root().join(&path).is_file() { return Ok(None); }
        (path, 0, atlas_action(action_id).map(|(_, times)| times.len()).unwrap_or(0))
    } else {
        let Some(action) = store.manifest(Some(pet_id))?.actions.into_iter()
            .find(|action| action.id == action_id && action.playable
                && matches!(action.source.as_str(), "atlas" | "extension")) else { return Ok(None); };
        (action.asset_path, action.row.unwrap_or(0), action.frame_count)
    };
    let path = if pet.status == "draft" {
        // 草稿基础条由固定目录派生，未成为图集前不在公开素材白名单；与保留草稿副本使用同一 canonical 边界。
        let root = canonical_root(store)?;
        let path = root.join(&path).canonicalize().map_err(|_| "草稿动作参考不可读取".to_string())?;
        if !path.starts_with(&root) || !path.is_file() { return Err("草稿动作参考越过运行目录边界".to_string()); }
        path
    } else {
        let relative = store.existing_asset_relative(&path).ok_or_else(|| "动作参考图片不可读取".to_string())?;
        store.root().join(relative)
    };
    let image = decode(&read_limited(&path)?)?;
    strip_metrics(&image, row, count).map(Some).ok_or_else(|| "动作参考图片尺寸不足".to_string())
}

fn original_running_metrics(store: &RuntimeStore, pet: &PetEntryFile) -> Result<Option<Vec<FrameMetrics>>, String> {
    if pet.status == "draft" { return registered_action_metrics(store, &pet.id, "running-right"); }
    if pet.spritesheet.trim().is_empty() { return Ok(None); }
    let relative = store.existing_asset_relative(&pet.spritesheet).ok_or_else(|| "原图集跑步参考不可读取".to_string())?;
    let image = decode(&read_limited(&store.root().join(relative))?)?;
    Ok(strip_metrics(&image, 1, 8))
}

fn chase_extension_warnings(store: &RuntimeStore, pet: &PetEntryFile) -> Vec<String> {
    let Some(extension) = pet.extension_assets.iter().find(|asset| asset.id == "chase-butterfly") else { return Vec::new(); };
    let Some(relative) = store.existing_asset_relative(&extension.strip) else { return Vec::new(); };
    let Ok(image) = read_limited(&store.root().join(relative)).and_then(|bytes| decode(&bytes)) else { return Vec::new(); };
    let Some(metrics) = strip_metrics(&image, 0, extension.frames.clamp(1, 8)) else { return Vec::new(); };
    let reference = original_running_metrics(store, pet).ok().flatten();
    chase_blocking_warnings(&metrics, reference.as_deref())
}

pub(crate) fn chase_extension_requires_fallback(store: &RuntimeStore, pet: &PetEntryFile) -> bool {
    !chase_extension_warnings(store, pet).is_empty()
}

fn review_action_quality(store: &RuntimeStore, request: &AssetImportRequest, metrics: &[FrameMetrics], playback_notice: bool) -> Vec<String> {
    let action_id = request.action_id.as_deref().unwrap_or_default();
    let label = request.action_label.as_deref().unwrap_or_default();
    let mut warnings = Vec::new();
    let reference = if chase_like(action_id, label) {
        match store.pet_entry(&request.pet_id).and_then(|pet| original_running_metrics(store, &pet)) {
            Ok(value) => value,
            Err(_) => { warnings.push("该宠物的正常跑步参考行无法读取，未进行跨动作体量与基线对比。".to_string()); None }
        }
    } else { None };
    warnings.extend(action_quality_warnings(metrics, action_id, label, reference.as_deref(), true));
    if playback_notice && action_id == "chase-butterfly" && !chase_blocking_warnings(metrics, reference.as_deref()).is_empty() {
        warnings.push("此追逐覆盖有多余物体、悬空或体量偏小问题，运行时保留本宠原图集的有效追逐帧；原图集没有时回退跑步帧。素材仍保留，便于重新检查。".to_string());
    }
    if QUALITY_BASIC_ACTIONS.contains(&action_id) {
        let mut all = Vec::new();
        for id in QUALITY_BASIC_ACTIONS {
            if id == action_id { all.extend_from_slice(metrics); continue; }
            match registered_action_metrics(store, &request.pet_id, id) {
                Ok(Some(frames)) => all.extend(frames),
                Ok(None) => return warnings, // 五组尚未齐全，不用不完整样本判断整图。
                Err(_) => { warnings.push("该宠物的部分基础动作无法读取，未进行五组整体体量对比。".to_string()); return warnings; }
            }
        }
        if let Some(warning) = basic_area_warning(&all) { warnings.push(warning); }
    }
    warnings
}

pub(crate) fn imported_action_quality_warnings(
    store: &RuntimeStore, request: &AssetImportRequest, image: &RgbaImage, count: usize,
) -> Vec<String> {
    let mut warnings = strip_metrics(image, 0, count).map(|metrics| review_action_quality(store, request, &metrics, true)).unwrap_or_default();
    if count > 1 && image.width() == (CELL_WIDTH * count) as u32 && image.height() == CELL_HEIGHT as u32 {
        let first = imageops::crop_imm(image, 0, 0, CELL_WIDTH as u32, CELL_HEIGHT as u32).to_image();
        if (1..count).all(|index| imageops::crop_imm(image, (index * CELL_WIDTH) as u32, 0, CELL_WIDTH as u32, CELL_HEIGHT as u32).to_image() == first) {
            warnings.push(IDENTICAL_FRAMES_WARNING.to_string());
        }
    }
    warnings
}

fn extend_unique(warnings: &mut Vec<String>, additions: impl IntoIterator<Item = String>) {
    for warning in additions {
        if !warnings.contains(&warning) { warnings.push(warning); }
    }
}

fn frame_preview(image: &RgbaImage, index: usize) -> Result<FramePreview, String> {
    Ok(FramePreview {
        index,
        data_url: data_url(image, false)?,
        width: image.width(),
        height: image.height(),
        bottom: alpha_bbox(image).map(|(_, y, _, h)| y + h),
    })
}

#[cfg(test)]
fn normalize(
    store: &RuntimeStore,
    ticket: &mut Ticket,
    rows: u32,
    columns: u32,
    remove_cyan: bool,
) -> Result<NormalizationPreview, String> {
    normalize_with_options(
        store,
        ticket,
        rows,
        columns,
        remove_cyan,
        &ActionNormalizeOptions::default(),
    )
}

fn normalize_with_options(
    store: &RuntimeStore,
    ticket: &mut Ticket,
    rows: u32,
    columns: u32,
    remove_cyan: bool,
    options: &ActionNormalizeOptions,
) -> Result<NormalizationPreview, String> {
    if ticket.request.kind != "action" {
        return Err("只有动作候选支持按格规范化".to_string());
    }
    if !(1..=16).contains(&columns) || !(1..=16).contains(&rows) {
        return Err("行数与列数必须在 1 到 16 之间".to_string());
    }
    let grid_cells = rows
        .checked_mul(columns)
        .filter(|total| (1..=16).contains(total))
        .ok_or_else(|| "行数乘列数必须在 1 到 16 之间".to_string())?;
    let count = options.frame_count.unwrap_or(grid_cells);
    if count == 0 || count > grid_cells || count > 16 {
        return Err("有效帧数不能超过网格总格数，且必须在 1 到 16 之间".to_string());
    }
    if atlas_action(ticket.request.action_id.as_deref().unwrap_or_default()).is_some()
        && count as usize != ticket.public.frames
    {
        return Err(format!(
            "这个标准动作需要 {} 帧，请调整行列数",
            ticket.public.frames
        ));
    }
    if ticket.image.width() < columns || ticket.image.height() < rows {
        return Err("原图太小，无法按指定行列切分".to_string());
    }
    let mut normalized = RgbaImage::new(CELL_WIDTH as u32 * count, CELL_HEIGHT as u32);
    let mut frames = Vec::new();
    let mut source_frames = Vec::new();
    let mut original_metrics = Vec::new();
    let (mut common_left, mut common_top, mut common_right, mut common_bottom) = (u32::MAX, u32::MAX, 0, 0);
    let standard_cells = ticket.image.width() == columns * CELL_WIDTH as u32
        && ticket.image.height() == rows * CELL_HEIGHT as u32;
    let chroma_opt = options.chroma.clone().unwrap_or(ChromaKeyOptions {
        enabled: remove_cyan,
        tolerance: 0.22,
        despill: true,
        feather: false,
        clear_enclosed_holes: false,
        target_rgb: None,
    });
    let apply_chroma = options.chroma.as_ref().map(|c| c.enabled).unwrap_or(remove_cyan);
    for index in 0..count {
        let (column, row) = (index % columns, index / columns);
        let (left, right) = (
            ticket.image.width() * column / columns,
            ticket.image.width() * (column + 1) / columns,
        );
        let (top, bottom) = (
            ticket.image.height() * row / rows,
            ticket.image.height() * (row + 1) / rows,
        );
        let mut frame =
            imageops::crop_imm(&ticket.image, left, top, right - left, bottom - top).to_image();
        if apply_chroma {
            remove_chroma_key_background(&mut frame, &chroma_opt)?;
        }
        for pixel in frame.pixels_mut() {
            if pixel.0[3] < 8 { pixel.0[3] = 0; }
        }
        let (x, y, width, height) = alpha_bbox(&frame)
            .ok_or_else(|| format!("第 {} 帧为空，请调整切分或背景选项", index + 1))?;
        original_metrics.push(frame_metrics(&frame, standard_cells));
        common_left = common_left.min(x); common_top = common_top.min(y);
        common_right = common_right.max(x + width); common_bottom = common_bottom.max(y + height);
        source_frames.push(frame);
    }
    // 同一动作共用一次缩放和平移，保留头部、手脚和跳跃的帧间位移。
    // 开启 upscale_small 时允许将小格网格图等比放大对齐标准角色体量，避免相对主形象严重缩水。
    let common_width = common_right - common_left;
    let common_height = common_bottom - common_top;
    let max_scale = if options.upscale_small { 2.4 } else { 1.0 };
    let target_w = if options.upscale_small { 172.0 } else { 180.0 };
    let target_h = if options.upscale_small { 192.0 } else { 200.0 };
    let scale = (target_w / common_width as f64)
        .min(target_h / common_height as f64)
        .min(max_scale);
    let scaled_width = ((common_width as f64 * scale).round() as u32).max(1);
    let scaled_height = ((common_height as f64 * scale).round() as u32).max(1);
    let mut first_frame: Option<RgbaImage> = None;
    let mut all_identical = count > 1;
    for (index, frame) in source_frames.iter().enumerate() {
        let mut content = RgbaImage::new(common_width, common_height);
        imageops::overlay(&mut content, frame, -i64::from(common_left), -i64::from(common_top));
        let mut content = if (scale - 1.0).abs() > 1e-3 {
            let filter = if scale > 1.0 {
                imageops::FilterType::Nearest
            } else {
                imageops::FilterType::Lanczos3
            };
            imageops::resize(&content, scaled_width, scaled_height, filter)
        } else {
            content
        };
        for pixel in content.pixels_mut() {
            if pixel.0[3] < 8 { pixel.0[3] = 0; }
        }
        if alpha_bbox(&content).is_none() {
            return Err(format!("第 {} 帧缩放后没有可见内容，请调整原图", index + 1));
        }
        let [dx, dy] = options.frame_offsets.get(index).copied().unwrap_or([0, 0]);
        let dx = i64::from(dx.clamp(-96, 96));
        let dy = i64::from(dy.clamp(-96, 96));
        let mut canvas = RgbaImage::new(CELL_WIDTH as u32, CELL_HEIGHT as u32);
        let base_x = ((CELL_WIDTH as i64 - i64::from(content.width())) / 2) + dx;
        let base_y = (206_i64 - i64::from(content.height())) + dy;
        imageops::overlay(&mut canvas, &content, base_x, base_y);
        if let Some(first) = first_frame.as_ref() { all_identical &= first == &canvas; }
        else { first_frame = Some(canvas.clone()); }
        imageops::replace(
            &mut normalized,
            &canvas,
            (index * CELL_WIDTH) as i64,
            0,
        );
        frames.push(frame_preview(&canvas, index)?);
    }
    let scale_note = if options.upscale_small && scale > 1.01 {
        "整组帧已按统一比例等比对齐标准体量与 206 像素脚底基线，保留帧间位移与跳跃高度；仍需逐帧检查边缘细节。"
    } else {
        "整组帧使用同一缩放和坐标平移，以最低点对齐 206 像素基线，保留帧间体量、位移和跳跃高度；不放大小图，仍需逐帧验收。"
    };
    let mut warnings = vec![scale_note.to_string()];
    if all_identical {
        warnings.push(IDENTICAL_FRAMES_WARNING.to_string());
    }
    if apply_chroma {
        warnings.push(CYAN_REVIEW_WARNING.to_string());
    }
    let original_warnings = if standard_cells {
        review_action_quality(store, &ticket.request, &original_metrics, false)
    } else {
        warnings.push("原分格不是 192×208；规范化前仅检查相对体量，像素基线、分离组件与跑步参考对比使用规范化结果，请另行核对原图高度差。".to_string());
        action_quality_warnings(&original_metrics, ticket.request.action_id.as_deref().unwrap_or_default(),
            ticket.request.action_label.as_deref().unwrap_or_default(), None, false)
    };
    warnings.extend(original_warnings.into_iter().map(|warning| format!("规范化前：{warning}")));
    if let Some(metrics) = strip_metrics(&normalized, 0, count as usize) {
        extend_unique(&mut warnings, review_action_quality(store, &ticket.request, &metrics, true));
    }
    ticket.public.width = normalized.width();
    ticket.public.height = normalized.height();
    ticket.public.frames = count as usize;
    // 规范化结果既用于预览也用于后续保存，必须保留完整 192×208 帧尺寸。
    ticket.public.preview_url = data_url(&normalized, false)?;
    ticket.public.normalized = true;
    ticket.public.warnings = warnings.clone();
    ticket.prepared = Some(normalized);
    Ok(NormalizationPreview {
        candidate: ticket.public.clone(),
        frames,
        warnings,
    })
}

fn safe_directory(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut current = root.to_path_buf();
    for component in Path::new(relative).components() {
        let Component::Normal(name) = component else {
            return Err("素材目录不合法".to_string());
        };
        current.push(name);
        if current.exists() {
            if !current.is_dir()
                || !current
                    .canonicalize()
                    .map_err(|_| "素材目录不可用".to_string())?
                    .starts_with(root)
            {
                return Err("素材目录越过运行目录边界".to_string());
            }
        } else {
            fs::create_dir(&current).map_err(|_| "无法准备素材目录".to_string())?;
        }
    }
    Ok(current)
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| "无法保存素材副本".to_string())?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "素材副本没有完整保存".to_string())
}

fn validate_action_image(ticket: &Ticket, image: &RgbaImage) -> Result<(), String> {
    if ticket.request.kind != "action" {
        return Ok(());
    }
    if image.height() != CELL_HEIGHT as u32
        || image.width() != CELL_WIDTH as u32 * ticket.public.frames as u32
    {
        return Err("动作条尺寸不正确，请先预览规范化结果再确认".to_string());
    }
    for index in 0..ticket.public.frames {
        if alpha_bbox(
            &imageops::crop_imm(
                image,
                index as u32 * CELL_WIDTH as u32,
                0,
                CELL_WIDTH as u32,
                CELL_HEIGHT as u32,
            )
            .to_image(),
        )
        .is_none()
        {
            return Err(format!("第 {} 帧为空，请重新选择素材", index + 1));
        }
    }
    Ok(())
}

fn preserve_draft_strip(store: &RuntimeStore, ticket: &Ticket) -> Result<(), String> {
    if ticket.request.kind != "action" || store.pet_entry(&ticket.request.pet_id)?.status != "draft"
    {
        return Ok(());
    }
    let Some(relative) = content::basic_action_path(
        &ticket.request.pet_id,
        ticket.request.action_id.as_deref().unwrap_or_default(),
    ) else {
        return Ok(());
    };
    let source = ticket.root.join(relative);
    if !source.exists() {
        return Ok(());
    }
    let source = source
        .canonicalize()
        .map_err(|_| "无法检查原草稿动作".to_string())?;
    if !source.starts_with(&ticket.root) {
        return Err("原草稿动作越过运行目录边界".to_string());
    }
    let bytes = read_limited(&source)?;
    let folder = safe_directory(
        &ticket.root,
        &format!("family/{}/material-history", ticket.request.pet_id),
    )?;
    write_new(
        &folder.join(format!("{}.png", Uuid::new_v4().simple())),
        &bytes,
    )
}

pub(crate) fn commit(store: &RuntimeStore, ids: Vec<String>, reviewed: bool) -> Result<CommitResult, String> {
    if !reviewed {
        return Err("请先检查候选图片并明确确认导入".to_string());
    }
    if ids.is_empty()
        || ids.len() > MAX_BATCH
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err("请选择 1 到 8 个不重复的候选".to_string());
    }
    let mut registry = tickets()
        .lock()
        .map_err(|_| "素材候选暂时不可用".to_string())?;
    // 任何运行目录、宠物版本、源文件变化都在整批写入前拒绝。
    let mut actions = HashSet::new();
    let mut target_pet = None;
    for id in &ids {
        let ticket = registry
            .get(id)
            .ok_or_else(|| "候选已失效，请重新选择图片".to_string())?;
        validate_ticket(store, ticket)?;
        if target_pet
            .as_ref()
            .is_some_and(|pet| pet != &ticket.request.pet_id)
        {
            return Err("同一批候选必须属于同一个宠物".to_string());
        }
        target_pet = Some(ticket.request.pet_id.clone());
        if digest(&read_limited(&ticket.source)?) != ticket.source_hash {
            return Err("源图片在预览后发生变化，请重新选择并确认".to_string());
        }
        if ticket.request.kind != "reference"
            && !actions.insert((
                ticket.request.pet_id.clone(),
                ticket.request.kind.clone(),
                ticket.request.action_id.clone(),
            ))
        {
            return Err("同一批不能重复覆盖同一个主形象或动作".to_string());
        }
        validate_action_image(ticket, ticket.prepared.as_ref().unwrap_or(&ticket.image))?;
    }
    let mut result = CommitResult {
        imported: Vec::new(),
        failures: Vec::new(),
    };
    for id in ids {
        let ticket = registry.remove(&id).expect("票据已在同一锁内检查");
        let outcome = (|| {
            let image = ticket.prepared.as_ref().unwrap_or(&ticket.image);
            let bytes = png(image)?;
            if bytes.len() > FILE_LIMIT {
                return Err("处理后的 PNG 超过 15 MB，请缩小原图后重试".to_string());
            }
            let folder = safe_directory(&ticket.root, "material-candidates")?;
            let target_directory = match ticket.request.kind.as_str() {
                "reference" => format!("family/{}/references", ticket.request.pet_id),
                "action"
                    if store.pet_entry(&ticket.request.pet_id)?.status == "draft"
                        && content::basic_action_path(
                            &ticket.request.pet_id,
                            ticket.request.action_id.as_deref().unwrap_or_default(),
                        )
                        .is_some() =>
                {
                    format!("family/{}/basic-actions", ticket.request.pet_id)
                }
                "action" => format!("family/{}/extensions", ticket.request.pet_id),
                _ => format!("family/{}", ticket.request.pet_id),
            };
            safe_directory(&ticket.root, &target_directory)?;
            let path = folder.join(format!("{}.png", Uuid::new_v4().simple()));
            write_new(&path, &bytes)?;
            preserve_draft_strip(store, &ticket)?;
            let mut assets = content::import_asset_files(store, &ticket.request, vec![path])?;
            for asset in &mut assets {
                asset.file_name = ticket.public.file_name.clone();
                extend_unique(&mut asset.warnings, ticket.public.warnings.clone());
            }
            Ok::<_, String>(assets)
        })();
        match outcome {
            Ok(assets) => result.imported.extend(assets),
            Err(message) => {
                let message = CommandError::from(message).message;
                result.failures.push(MaterialFailure {
                    ticket_id: id,
                    message: format!(
                        "{message}。该项未完整导入，已保存的副本会保留，请刷新素材后核对。"
                    ),
                });
            }
        }
    }
    Ok(result)
}

fn emit_changes(app: &AppHandle, store: &RuntimeStore) {
    let _ = app.emit("runtime-changed", ());
    if let Ok(manifest) = store.manifest(None) {
        let _ = app.emit_to("pet", "pet-manifest-changed", &manifest);
        let _ = app.emit_to("quick-menu", "pet-manifest-changed", &manifest);
    }
}

#[tauri::command]
pub async fn select_material_candidates(
    app: AppHandle,
    state: State<'_, AppState>,
    request: AssetImportRequest,
) -> CommandResult<Vec<MaterialCandidate>> {
    let store = RuntimeStore::locate(&app)?;
    validate_request(&store, &request)?;
    let io = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let selected = content::select_asset_files(&store, &request)?;
        if selected.is_empty() {
            return Ok(Vec::new());
        }
        let _guard = io.lock().map_err(|_| "素材读取暂时不可用".to_string())?;
        let first = selected[0].clone();
        let result = prepare(&store, request.clone(), selected)?;
        if let Err(error) = content::remember_file_directory(
            &store,
            content::asset_dialog_directory_key(&request.kind),
            &first,
        ) {
            if let Ok(mut registry) = tickets().lock() {
                for candidate in &result {
                    registry.remove(&candidate.ticket_id);
                }
            }
            return Err(error);
        }
        Ok::<_, String>(result)
    })
    .await
    .map_err(|_| "选择素材操作没有完成".to_string())??)
}

#[tauri::command]
pub fn prepare_material_candidates(
    app: AppHandle,
    state: State<'_, AppState>,
    request: AssetImportRequest,
    paths: Vec<String>,
) -> CommandResult<Vec<MaterialCandidate>> {
    let store = RuntimeStore::locate(&app)?;
    let _guard = state.lock_io("素材读取暂时不可用")?;
    Ok(prepare(
        &store,
        request,
        paths.into_iter().map(PathBuf::from).collect(),
    )?)
}

#[tauri::command]
pub fn preview_action_normalization(
    app: AppHandle,
    state: State<'_, AppState>,
    ticket_id: String,
    rows: u32,
    columns: u32,
    remove_cyan: bool,
    options: Option<ActionNormalizeOptions>,
) -> CommandResult<NormalizationPreview> {
    let store = RuntimeStore::locate(&app)?;
    let _guard = state.lock_io("素材预览暂时不可用")?;
    let mut registry = tickets()
        .lock()
        .map_err(|_| "素材候选暂时不可用".to_string())?;
    let used = registry
        .values()
        .map(|ticket| {
            ticket.image.as_raw().len()
                + ticket
                    .prepared
                    .as_ref()
                    .map(|image| image.as_raw().len())
                    .unwrap_or(0)
        })
        .sum::<usize>();
    let ticket = registry
        .get_mut(&ticket_id)
        .ok_or_else(|| "候选已失效，请重新选择图片".to_string())?;
    validate_ticket(&store, ticket)?;
    let opts = options.unwrap_or_default();
    let cell_count = opts
        .frame_count
        .unwrap_or_else(|| rows.saturating_mul(columns))
        .min(16) as usize;
    let prepared_bytes = cell_count * CELL_WIDTH * CELL_HEIGHT * 4;
    if used
        - ticket
            .prepared
            .as_ref()
            .map(|image| image.as_raw().len())
            .unwrap_or(0)
        + prepared_bytes
        > MEMORY_LIMIT
    {
        return Err("待处理素材过多，请先确认或关闭其它候选".to_string().into());
    }
    Ok(normalize_with_options(
        &store,
        ticket,
        rows,
        columns,
        remove_cyan,
        &opts,
    )?)
}

#[tauri::command]
pub fn commit_material_candidates(
    app: AppHandle,
    state: State<'_, AppState>,
    ticket_ids: Vec<String>,
    reviewed: bool,
) -> CommandResult<CommitResult> {
    let store = RuntimeStore::locate(&app)?;
    let _guard = state.lock_io("素材导入暂时不可用")?;
    let result = commit(&store, ticket_ids, reviewed)?;
    emit_changes(&app, &store);
    Ok(result)
}

#[tauri::command]
pub fn discard_material_candidates(ticket_ids: Vec<String>) -> CommandResult<()> {
    let mut registry = tickets()
        .lock()
        .map_err(|_| "素材候选暂时不可用".to_string())?;
    for id in ticket_ids {
        registry.remove(&id);
    }
    Ok(())
}

#[tauri::command]
pub fn unlink_pet_identity(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> CommandResult<PetSetupStatus> {
    let store = RuntimeStore::locate(&app)?;
    let _guard = state.lock_io("素材资料暂时不可用")?;
    let result = content::unlink_pet_identity(&store, &pet_id)?;
    emit_changes(&app, &store);
    Ok(result)
}

#[tauri::command]
pub fn unlink_draft_action(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
    action_id: String,
) -> CommandResult<PetSetupStatus> {
    let store = RuntimeStore::locate(&app)?;
    let _guard = state.lock_io("素材资料暂时不可用")?;
    let result = content::unlink_draft_action(&store, &pet_id, &action_id)?;
    emit_changes(&app, &store);
    Ok(result)
}

fn contact_sheet(store: &RuntimeStore, pet_id: &str) -> Result<(ContactSheet, RgbaImage), String> {
    let manifest = store.manifest(Some(pet_id))?;
    if manifest.actions.len() > 60 {
        return Err("动作超过 60 组，请先整理动作后再生成联系表".to_string());
    }
    let mut groups = Vec::new();
    let mut warnings = Vec::new();
    let mut images = HashMap::new();
    let mut rows = Vec::new();
    let pet = store.pet_entry(pet_id)?;
    let running_reference = original_running_metrics(store, &pet);
    let blocked_chase_warnings = chase_extension_warnings(store, &pet);
    if !blocked_chase_warnings.is_empty() {
        warnings.extend(blocked_chase_warnings.into_iter().map(|warning| format!("追蝴蝶登记覆盖：{warning}")));
        warnings.push("追蝴蝶的问题覆盖已保留在本地；本联系表与运行时使用原图集的有效追逐帧，没有时使用跑步帧。".to_string());
    }
    let mut basic_metrics = HashMap::new();
    for action in manifest.actions {
        if !action.playable || !matches!(action.source.as_str(), "atlas" | "extension") {
            continue;
        }
        let Some(relative) = store.existing_asset_relative(&action.asset_path) else {
            warnings.push(format!("{}：登记图片不可读取，已跳过", action.label));
            continue;
        };
        if !images.contains_key(&relative) {
            match read_limited(&store.root().join(&relative)).and_then(|bytes| decode(&bytes)) {
                Ok(image) => {
                    if images
                        .values()
                        .map(|image: &RgbaImage| image.as_raw().len())
                        .sum::<usize>()
                        + image.as_raw().len()
                        > MEMORY_LIMIT
                    {
                        return Err("动作图片总量过大，请分组整理后再生成联系表".to_string());
                    }
                    images.insert(relative.clone(), image);
                }
                Err(_) => {
                    warnings.push(format!("{}：图片内容无法解析，已跳过", action.label));
                    continue;
                }
            }
        }
        let image = &images[&relative];
        let top = action.row.unwrap_or(0) as u32 * CELL_HEIGHT as u32;
        if image.width() < action.frame_count as u32 * CELL_WIDTH as u32
            || image.height() < top + CELL_HEIGHT as u32
        {
            warnings.push(format!("{}：图片尺寸不足，已跳过", action.label));
            continue;
        }
        let mut frames = Vec::new();
        let row_frames = action.frame_count.min(16);
        let mut row = RgbaImage::new(CELL_WIDTH as u32 * row_frames.max(8) as u32, CELL_HEIGHT as u32);
        for index in 0..row_frames {
            let frame = imageops::crop_imm(
                image,
                index as u32 * CELL_WIDTH as u32,
                top,
                CELL_WIDTH as u32,
                CELL_HEIGHT as u32,
            )
            .to_image();
            if alpha_bbox(&frame).is_none() {
                warnings.push(format!("{}：第 {} 帧为空", action.label, index + 1));
            }
            frames.push(frame_preview(&frame, index)?);
            imageops::replace(&mut row, &frame, index as i64 * CELL_WIDTH as i64, 0);
        }
        if let Some(metrics) = strip_metrics(&row, 0, action.frame_count) {
            warnings.extend(action_quality_warnings(&metrics, &action.id, &action.label,
                running_reference.as_ref().ok().and_then(|value| value.as_deref()), true)
                .into_iter().map(|warning| format!("{}：{warning}", action.label)));
            if chase_like(&action.id, &action.label) && running_reference.is_err() {
                warnings.push(format!("{}：正常跑步参考行无法读取，未进行跨动作体量与基线对比。", action.label));
            }
            if QUALITY_BASIC_ACTIONS.contains(&action.id.as_str()) {
                basic_metrics.insert(action.id.clone(), metrics);
            }
        }
        groups.push(ContactGroup {
            action_id: action.id,
            label: action.label,
            frames,
        });
        rows.push(row);
    }
    if groups.is_empty() {
        return Err("当前没有可读取的动作帧，请先导入动作素材".to_string());
    }
    if QUALITY_BASIC_ACTIONS.iter().all(|id| basic_metrics.contains_key(*id)) {
        let all: Vec<_> = basic_metrics.into_values().flatten().collect();
        if let Some(warning) = basic_area_warning(&all) { warnings.push(warning); }
    }
    let canvas_width = rows.iter().map(|row| row.width()).max().unwrap_or(CELL_WIDTH as u32 * 8);
    let mut canvas = RgbaImage::new(
        canvas_width,
        CELL_HEIGHT as u32 * rows.len() as u32,
    );
    for (index, row) in rows.iter().enumerate() {
        imageops::replace(&mut canvas, row, 0, index as i64 * CELL_HEIGHT as i64);
    }
    warnings.push("导出 PNG 按预览中的动作顺序逐行排列，动作名称请参照本页。".to_string());
    Ok((ContactSheet { groups, warnings }, canvas))
}

#[tauri::command]
pub fn get_pet_contact_sheet(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> CommandResult<ContactSheet> {
    let store = RuntimeStore::locate(&app)?;
    let _guard = state.lock_io("动作联系表暂时不可用")?;
    Ok(contact_sheet(&store, &pet_id)?.0)
}

#[tauri::command]
pub async fn export_pet_contact_sheet(
    app: AppHandle,
    state: State<'_, AppState>,
    pet_id: String,
) -> CommandResult<ExportResult> {
    let store = RuntimeStore::locate(&app)?;
    let io = state.io_lock_handle();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let (bytes, directory) = {
            let _guard = io.lock().map_err(|_| "动作联系表暂时不可用".to_string())?;
            (
                png(&contact_sheet(&store, &pet_id)?.1)?,
                content::dialog_directory(&store, "default_export_dir")?,
            )
        };
        let selected = rfd::FileDialog::new()
            .set_directory(directory)
            .set_file_name("pet-contact-sheet.png")
            .add_filter("PNG 动作联系表", &["png"])
            .save_file();
        let Some(path) = selected else {
            return Ok(ExportResult { saved: false });
        };
        // 原生保存框负责用户的覆盖确认；对话框期间没有持有运行目录写锁。
        let _guard = io
            .lock()
            .map_err(|_| "导出目录偏好暂时不可用".to_string())?;
        fs::write(&path, &bytes).map_err(|_| "无法保存动作联系表".to_string())?;
        content::remember_file_directory(&store, "default_export_dir", &path)
            .map_err(|_| "联系表已保存，但默认导出目录未能更新".to_string())?;
        Ok::<_, String>(ExportResult { saved: true })
    })
    .await
    .map_err(|_| "导出动作联系表没有完成".to_string())??)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> RuntimeStore {
        let store = RuntimeStore::temp_test("material-tickets");
        fs::create_dir_all(store.root().join("family/qa-pet")).unwrap();
        store.write_value("pet-family.json",&json!({"current_pet_id":"qa-pet","pets":[{"id":"qa-pet","display_name":"虚构像素测试","status":"draft","supported_actions":[],"extension_assets":[]}]})).unwrap();
        store
            .write_value(
                "desktop-pet-settings.json",
                &json!({"quick_menu_actions":["idle","waving"]}),
            )
            .unwrap();
        store
    }
    fn request(kind: &str, action: Option<&str>) -> AssetImportRequest {
        AssetImportRequest {
            pet_id: "qa-pet".into(),
            kind: kind.into(),
            action_id: action.map(str::to_owned),
            action_label: Some("虚构像素测试".into()),
            story_id: None,
        }
    }
    fn source(store: &RuntimeStore, name: &str, color: [u8; 4]) -> PathBuf {
        let path = store.root().join(name);
        RgbaImage::from_pixel(16, 16, image::Rgba(color))
            .save(&path)
            .unwrap();
        path
    }
    fn discard(ids: &[String]) {
        let mut registry = tickets().lock().unwrap();
        for id in ids {
            registry.remove(id);
        }
    }

    fn quality_strip(count: usize, width: u32, height: u32, bottom: u32) -> RgbaImage {
        let mut image = RgbaImage::new((count * CELL_WIDTH) as u32, CELL_HEIGHT as u32);
        for frame in 0..count {
            for y in bottom - height..bottom {
                for x in 30..30 + width {
                    image.put_pixel(frame as u32 * CELL_WIDTH as u32 + x, y, image::Rgba([70, 90, 110, 255]));
                }
            }
        }
        image
    }

    #[test]
    fn material_quality_uses_tk_medians_strict_edges_and_four_connected_alpha() {
        assert_eq!(median([100, 200].into_iter()), 150.0);
        let metric = |area, bottom, component| FrameMetrics { area, bottom: Some(bottom), components: vec![100, component] };
        let edges = [metric(55, 190, 39), metric(100, 200, 39), metric(100, 190, 39), metric(180, 200, 39)];
        assert!(action_quality_warnings(&edges, "running", "", None, true).is_empty());
        let outside = [metric(54, 189, 40), metric(100, 200, 40), metric(100, 190, 39), metric(181, 200, 39)];
        let warnings = action_quality_warnings(&outside, "chase-butterfly", "", None, true);
        assert!(warnings.iter().any(|text| text.contains("体积差异")));
        assert!(warnings.iter().any(|text| text.contains("基线抖动")));
        assert!(warnings.iter().any(|text| text.contains("只应该画宠物本体")));
        let reference = [metric(100, 200, 0)];
        let at_reference_edges = [metric(82, 184, 0)];
        assert!(action_quality_warnings(&at_reference_edges, "chase-butterfly", "", Some(&reference), true).is_empty());
        let below_reference = [metric(81, 183, 0)];
        assert_eq!(action_quality_warnings(&below_reference, "chase-butterfly", "", Some(&reference), true).len(), 2);
        assert!(basic_area_warning(&[metric(45, 200, 0), metric(100, 200, 0), metric(240, 200, 0)]).is_none());
        assert!(basic_area_warning(&[metric(44, 200, 0), metric(100, 200, 0), metric(241, 200, 0)]).is_some());

        let mut alpha = RgbaImage::new(24, 16);
        for (left, top, width, height, opacity) in [(0, 0, 4, 4, 21), (4, 4, 4, 4, 255), (12, 0, 3, 5, 255), (16, 8, 8, 8, 20)] {
            for y in top..top + height { for x in left..left + width {
                alpha.put_pixel(x, y, image::Rgba([1, 2, 3, opacity]));
            }}
        }
        assert_eq!(alpha_components(&alpha), vec![16, 16]); // 斜接触不合并，15 像素和 alpha=20 不计。
    }

    #[test]
    fn material_quality_survives_alignment_uses_target_pet_and_reaches_commit() {
        let store = fixture();
        let run_path = store.root().join(content::basic_action_path("qa-pet", "running-right").unwrap());
        fs::create_dir_all(run_path.parent().unwrap()).unwrap();
        quality_strip(8, 40, 40, 206).save(&run_path).unwrap();
        let mut family = store.read_value("pet-family.json").unwrap();
        family["current_pet_id"] = json!("other-pet");
        family["pets"].as_array_mut().unwrap().push(json!({"id":"other-pet","display_name":"另一个测试宠物","status":"draft","supported_actions":[],"extension_assets":[]}));
        store.write_value("pet-family.json", &family).unwrap();
        let source = store.root().join("chase-quality.png");
        quality_strip(8, 30, 30, 180).save(&source).unwrap();
        let before = fs::read(&source).unwrap();
        let run_before = fs::read(&run_path).unwrap();
        let public = prepare(&store, request("action", Some("chase-butterfly")), vec![source.clone()]).unwrap().remove(0);
        assert!(public.warnings.iter().any(|warning| warning.contains("脚底基线明显高于")));
        {
            let mut registry = tickets().lock().unwrap();
            let ticket = registry.get_mut(&public.ticket_id).unwrap();
            let preview = normalize(&store, ticket, 1, 8, false).unwrap();
            assert!(preview.frames.iter().all(|frame| frame.bottom == Some(206)));
            assert!(preview.warnings.iter().any(|warning| warning.starts_with("规范化前：") && warning.contains("脚底基线明显高于")));
            assert!(preview.warnings.iter().any(|warning| warning.contains("视觉体积小于")));
        }
        let committed = commit(&store, vec![public.ticket_id], true).unwrap();
        assert!(committed.failures.is_empty());
        assert!(committed.imported[0].warnings.iter().any(|warning| warning.contains("规范化前：追蝴蝶动作的脚底基线明显高于")));
        assert_eq!(fs::read(source).unwrap(), before);
        assert_eq!(fs::read(run_path).unwrap(), run_before);
        assert_eq!(store.current_pet_id().unwrap(), "other-pet");
    }

    #[test]
    fn material_quality_checks_complete_five_actions_before_assembly_and_contact_sheet() {
        let store = fixture();
        for id in QUALITY_BASIC_ACTIONS.into_iter().filter(|id| *id != "jumping") {
            let path = store.root().join(content::basic_action_path("qa-pet", id).unwrap());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let count = atlas_action(id).unwrap().1.len();
            quality_strip(count, 10, 10, 206).save(&path).unwrap();
        }
        let mut family = store.read_value("pet-family.json").unwrap();
        family["pets"][0]["supported_actions"] = json!(["idle", "running-right", "running-left", "waving"]);
        store.write_value("pet-family.json", &family).unwrap();
        let source = store.root().join("large-jump.png");
        quality_strip(5, 50, 50, 206).save(&source).unwrap();
        let original = fs::read(&source).unwrap();
        let public = prepare(&store, request("action", Some("jumping")), vec![source.clone()]).unwrap().remove(0);
        assert!(public.warnings.iter().any(|warning| warning.contains("基础图集部分帧")));
        let imported = commit(&store, vec![public.ticket_id], true).unwrap();
        assert!(imported.failures.is_empty());
        assert!(imported.imported[0].warnings.iter().any(|warning| warning.contains("基础图集部分帧")));
        assert_eq!(store.pet_entry("qa-pet").unwrap().status, "ready");
        assert!(contact_sheet(&store, "qa-pet").unwrap().0.warnings.iter().any(|warning| warning.contains("基础图集部分帧")));
        assert_eq!(fs::read(source).unwrap(), original);
    }

    #[test]
    fn material_quality_common_import_reports_warnings_without_preview() {
        let store = fixture();
        let path = store.root().join("direct-waving.png");
        let mut image = quality_strip(4, 10, 10, 206);
        imageops::replace(&mut image, &quality_strip(1, 50, 50, 206), 0, 0);
        image.save(&path).unwrap();
        let source = fs::read(&path).unwrap();
        // 旧直接导入和生成结果均使用这个公共导入入口，不能只在候选预览里检查。
        let result = content::import_asset_files(&store, &request("action", Some("waving")), vec![path.clone()]).unwrap();
        assert!(result[0].warnings.iter().any(|warning| warning.contains("部分帧体积差异")));
        assert_eq!(fs::read(path).unwrap(), source);
    }

    #[test]
    fn material_quality_chase_fallback_preserves_original_atlas_then_running_and_only_blocks_three_issues() {
        let store = fixture();
        let atlas_path = store.root().join("family/qa-pet/atlas.png");
        let chase_path = store.root().join("family/qa-pet/chase.png");
        let running_path = store.root().join("family/qa-pet/run-override.png");
        let mut atlas = RgbaImage::new(1536, 19 * CELL_HEIGHT as u32);
        imageops::replace(&mut atlas, &quality_strip(8, 40, 40, 206), 0, CELL_HEIGHT as i64);
        imageops::replace(&mut atlas, &quality_strip(8, 40, 40, 206), 0, 17 * CELL_HEIGHT as i64);
        atlas.save(&atlas_path).unwrap();
        quality_strip(8, 20, 20, 170).save(&chase_path).unwrap();
        // 若错误地取跑步覆盖作基准，该追逐条不会被拒绝；必须读原图集 row1。
        quality_strip(8, 10, 10, 160).save(&running_path).unwrap();
        let mut family = store.read_value("pet-family.json").unwrap();
        family["current_pet_id"] = json!("another");
        family["pets"][0]["status"] = json!("ready");
        family["pets"][0]["spritesheet"] = json!("family/qa-pet/atlas.png");
        family["pets"][0]["supported_actions"] = json!(["running-right", "chase-butterfly", "custom:test"]);
        family["pets"][0]["extension_assets"] = json!([
            {"id":"chase-butterfly","strip":"family/qa-pet/chase.png","frames":8},
            {"id":"running-right","strip":"family/qa-pet/run-override.png","frames":8},
            {"id":"custom:test","label":"蝴蝶测试","strip":"family/qa-pet/chase.png","frames":8}
        ]);
        family["pets"].as_array_mut().unwrap().push(json!({"id":"another","status":"draft"}));
        store.write_value("pet-family.json", &family).unwrap();
        let family_before = fs::read(store.root().join("pet-family.json")).unwrap();
        let atlas_before = fs::read(&atlas_path).unwrap();
        let chase_before = fs::read(&chase_path).unwrap();
        let manifest = store.manifest(Some("qa-pet")).unwrap();
        let chase = manifest.actions.iter().find(|action| action.id == "chase-butterfly").unwrap();
        assert_eq!((chase.source.as_str(), chase.row), ("atlas", Some(17)));
        assert!(chase.playable);
        assert_eq!(manifest.actions.iter().find(|action| action.id == "custom:test").unwrap().source, "extension");
        let sheet = contact_sheet(&store, "qa-pet").unwrap().0;
        assert!(sheet.warnings.iter().any(|warning| warning.contains("登记覆盖") && warning.contains("脚底基线明显高于")));
        assert_eq!(fs::read(&atlas_path).unwrap(), atlas_before);
        assert_eq!(fs::read(&chase_path).unwrap(), chase_before);
        assert_eq!(fs::read(store.root().join("pet-family.json")).unwrap(), family_before);

        imageops::replace(&mut atlas, &RgbaImage::new(1536, CELL_HEIGHT as u32), 0, 17 * CELL_HEIGHT as i64);
        atlas.save(&atlas_path).unwrap();
        let manifest = store.manifest(Some("qa-pet")).unwrap();
        let chase = manifest.actions.iter().find(|action| action.id == "chase-butterfly").unwrap();
        assert_eq!(chase.asset_path, "family/qa-pet/run-override.png");
        assert_eq!(chase.source, "extension");
        assert!(chase.playable);

        let mut harmless = quality_strip(8, 40, 40, 206);
        imageops::replace(&mut harmless, &quality_strip(1, 80, 40, 190), 0, 0);
        harmless.save(&chase_path).unwrap();
        let warnings = imported_action_quality_warnings(&store, &request("action", Some("chase-butterfly")), &harmless, 8);
        assert!(warnings.iter().any(|warning| warning.contains("体积差异")));
        assert!(warnings.iter().any(|warning| warning.contains("基线抖动")));
        let manifest = store.manifest(Some("qa-pet")).unwrap();
        let chase = manifest.actions.iter().find(|action| action.id == "chase-butterfly").unwrap();
        assert_eq!(chase.asset_path, "family/qa-pet/chase.png");
        assert_eq!(chase.source, "extension");
    }

    #[test]
    fn material_tickets_reject_unreviewed_stale_family_root_and_expiry_without_writes() {
        let store = fixture();
        let path = source(&store, "source.png", [1, 2, 3, 255]);
        let candidates = prepare(&store, request("identity", None), vec![path]).unwrap();
        let ids = vec![candidates[0].ticket_id.clone()];
        let before = fs::read(store.root().join("pet-family.json")).unwrap();
        assert!(commit(&store, ids.clone(), false).is_err());
        assert_eq!(
            fs::read(store.root().join("pet-family.json")).unwrap(),
            before
        );
        let other = fixture();
        assert!(commit(&other, ids.clone(), true)
            .err()
            .unwrap()
            .contains("运行目录已切换"));
        let mut changed = store.read_value("pet-family.json").unwrap();
        changed["pets"][0]["display_name"] = json!("更名后");
        store.write_value("pet-family.json", &changed).unwrap();
        assert!(commit(&store, ids.clone(), true)
            .err()
            .unwrap()
            .contains("登记已变化"));
        fs::write(store.root().join("pet-family.json"), &before).unwrap();
        tickets().lock().unwrap().get_mut(&ids[0]).unwrap().expires =
            Instant::now() - Duration::from_secs(1);
        assert!(commit(&store, ids.clone(), true)
            .err()
            .unwrap()
            .contains("已过期"));
        assert_eq!(
            fs::read(store.root().join("pet-family.json")).unwrap(),
            before
        );
        discard(&ids);
    }

    #[test]
    fn material_tickets_verify_all_source_hashes_before_any_batch_write() {
        let store = fixture();
        let first = source(&store, "first.png", [1, 2, 3, 255]);
        let second = source(&store, "second.png", [4, 5, 6, 255]);
        let before = fs::read(store.root().join("pet-family.json")).unwrap();
        let candidates = prepare(
            &store,
            request("reference", None),
            vec![first.clone(), second.clone()],
        )
        .unwrap();
        let ids = candidates
            .iter()
            .map(|item| item.ticket_id.clone())
            .collect::<Vec<_>>();
        RgbaImage::from_pixel(16, 16, image::Rgba([7, 8, 9, 255]))
            .save(&second)
            .unwrap();
        assert!(commit(&store, ids.clone(), true)
            .err()
            .unwrap()
            .contains("源图片"));
        assert_eq!(
            fs::read(store.root().join("pet-family.json")).unwrap(),
            before
        );
        assert!(!store.root().join("material-candidates").exists());
        assert!(first.is_file() && second.is_file());
        let json = serde_json::to_string(&candidates).unwrap();
        assert!(!json.contains(&store.root().to_string_lossy().replace('\\', "\\\\")));
        discard(&ids);
    }

    #[test]
    fn material_normalization_keeps_ratio_baseline_explicit_cyan_and_original_bytes() {
        let store = fixture();
        let path = store.root().join("grid.png");
        let mut grid = RgbaImage::from_pixel(80, 80, image::Rgba([0, 255, 255, 255]));
        for index in 0..4 {
            for y in 4..24 {
                for x in 5..15 {
                    grid.put_pixel(
                        index % 2 * 40 + x,
                        index / 2 * 40 + y,
                        image::Rgba([100 + index as u8, 20, 30, 255]),
                    );
                }
            }
        }
        grid.save(&path).unwrap();
        let original = fs::read(&path).unwrap();
        let public = prepare(
            &store,
            request("action", Some("waving")),
            vec![path.clone()],
        )
        .unwrap()
        .remove(0);
        {
            let mut registry = tickets().lock().unwrap();
            let ticket = registry.get_mut(&public.ticket_id).unwrap();
            assert!(normalize(&store, ticket, 1, 3, true).is_err());
            let opaque = normalize(&store, ticket, 2, 2, false).unwrap();
            assert_eq!(opaque.frames.len(), 4);
            assert_eq!(
                alpha_bbox(ticket.prepared.as_ref().unwrap()),
                Some((76, 166, 616, 40))
            );
            let normalized = normalize(&store, ticket, 2, 2, true).unwrap();
            assert!(normalized.candidate.normalized);
            assert_eq!(
                (normalized.candidate.width, normalized.candidate.height),
                (768, 208)
            );
            assert!(normalized
                .frames
                .iter()
                .all(|frame| frame.bottom == Some(206)));
            let first =
                imageops::crop_imm(ticket.prepared.as_ref().unwrap(), 0, 0, 192, 208).to_image();
            assert_eq!(alpha_bbox(&first), Some((91, 186, 10, 20)));
            assert_eq!(first.get_pixel(91, 186).0, [100, 20, 30, 255]);
        }
        let old_path = store
            .root()
            .join(content::basic_action_path("qa-pet", "waving").unwrap());
        fs::create_dir_all(old_path.parent().unwrap()).unwrap();
        RgbaImage::from_pixel(768, 208, image::Rgba([5, 6, 7, 255]))
            .save(&old_path)
            .unwrap();
        let old = fs::read(&old_path).unwrap();
        let result = commit(&store, vec![public.ticket_id], true).unwrap();
        assert_eq!(result.imported.len(), 1);
        assert!(result.failures.is_empty());
        assert_eq!(fs::read(path).unwrap(), original);
        let history = fs::read_dir(store.root().join("family/qa-pet/material-history"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(fs::read(history).unwrap(), old);
        let imported = decode(&fs::read(&old_path).unwrap()).unwrap();
        assert_eq!(
            alpha_bbox(&imageops::crop_imm(&imported, 0, 0, 192, 208).to_image()),
            Some((91, 186, 10, 20))
        );
    }

    #[test]
    fn material_normalization_preserves_body_size_and_jump_offsets_across_frames() {
        let store = fixture();
        let path = store.root().join("motion-offsets.png");
        let mut original = RgbaImage::new(400, 300);
        // 相同身体移动 10px、上跳 30px，第二帧另有伸出的手；不能逐帧缩放、贴底。
        for frame in 0..2 {
            for y in 100 - frame * 30..180 - frame * 30 {
                for x in 60 + frame * 10..100 + frame * 10 {
                    original.put_pixel(frame * 200 + x, y, image::Rgba([90, 70, 50, 255]));
                }
            }
        }
        original.put_pixel(330, 100, image::Rgba([90, 70, 50, 255]));
        original.save(&path).unwrap();
        let public = prepare(&store, request("action", Some("custom:motion-offsets")), vec![path.clone()]).unwrap().remove(0);
        {
            let mut registry = tickets().lock().unwrap();
            let ticket = registry.get_mut(&public.ticket_id).unwrap();
            let result = normalize(&store, ticket, 1, 2, false).unwrap();
            let strip = ticket.prepared.as_ref().unwrap();
            let first = imageops::crop_imm(strip, 0, 0, 192, 208).to_image();
            let second = imageops::crop_imm(strip, 192, 0, 192, 208).to_image();
            assert_eq!(alpha_bbox(&first), Some((60, 126, 40, 80)));
            assert_eq!(alpha_bbox(&second), Some((70, 96, 61, 80)));
            assert_eq!(second.get_pixel(109, 175).0[3], 255);
            assert_eq!(second.get_pixel(110, 175).0[3], 0);
            assert_eq!(result.frames.iter().map(|frame| frame.bottom).collect::<Vec<_>>(), vec![Some(206), Some(176)]);
        }
        assert_eq!(decode(&fs::read(path).unwrap()).unwrap(), original);
        discard(&[public.ticket_id]);
    }

    #[test]
    fn material_normalization_keeps_nondivisible_last_pixel_and_ignores_invisible_noise() {
        let store = fixture();
        let path = store.root().join("uneven-grid.png");
        let mut original = RgbaImage::new(7, 10);
        original.put_pixel(0, 0, image::Rgba([255, 0, 0, 7]));
        original.put_pixel(3, 0, image::Rgba([255, 0, 0, 1]));
        original.put_pixel(2, 4, image::Rgba([255, 255, 255, 255]));
        original.put_pixel(6, 4, image::Rgba([80, 90, 100, 255]));
        original.save(&path).unwrap();
        let public = prepare(&store, request("action", Some("custom:uneven-grid")), vec![path]).unwrap().remove(0);
        {
            let mut registry = tickets().lock().unwrap();
            let ticket = registry.get_mut(&public.ticket_id).unwrap();
            let result = normalize(&store, ticket, 1, 2, false).unwrap();
            let strip = ticket.prepared.as_ref().unwrap();
            assert_eq!(strip.get_pixel(95, 205).0, [255, 255, 255, 255]);
            assert_eq!(strip.get_pixel(192 + 96, 205).0, [80, 90, 100, 255]);
            assert_eq!(strip.pixels().filter(|pixel| pixel.0[3] > 0).count(), 2);
            assert_eq!(result.frames[1].bottom, Some(206));
        }
        discard(&[public.ticket_id]);
    }

    #[test]
    fn material_normalization_warns_about_identical_frames_and_rejects_invisible_frames() {
        let store = fixture();
        let path = store.root().join("static-motion.png");
        quality_strip(2, 10, 20, 206).save(&path).unwrap();
        let public = prepare(&store, request("action", Some("custom:static-motion")), vec![path]).unwrap().remove(0);
        assert!(public.warnings.iter().any(|warning| warning.contains("所有帧完全相同")));
        {
            let mut registry = tickets().lock().unwrap();
            let ticket = registry.get_mut(&public.ticket_id).unwrap();
            let result = normalize(&store, ticket, 1, 2, false).unwrap();
            assert!(result.candidate.warnings.iter().any(|warning| warning.contains("所有帧完全相同")));
            imageops::replace(&mut ticket.image, &RgbaImage::from_pixel(192, 208, image::Rgba([90, 70, 50, 7])), 192, 0);
            assert!(normalize(&store, ticket, 1, 2, false).err().unwrap().contains("第 2 帧为空"));
            assert!(validate_action_image(ticket, &ticket.image).unwrap_err().contains("第 2 帧为空"));
        }
        discard(&[public.ticket_id]);
    }

    #[test]
    fn material_commit_reports_partial_results_and_consumes_tickets() {
        let store = fixture();
        let path = source(&store, "source.png", [10, 20, 30, 255]);
        let first = prepare(&store, request("identity", None), vec![path.clone()])
            .unwrap()
            .remove(0);
        let second = prepare(&store, request("reference", None), vec![path.clone()])
            .unwrap()
            .remove(0);
        fs::write(
            store.root().join("family/qa-pet/references"),
            b"isolated test: folder unavailable",
        )
        .unwrap();
        let ids = vec![first.ticket_id, second.ticket_id];
        let result = commit(&store, ids.clone(), true).unwrap();
        assert_eq!(result.imported.len(), 1);
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.failures[0].ticket_id, ids[1]);
        assert!(!store.pet_entry("qa-pet").unwrap().identity_image.is_empty());
        assert!(store
            .pet_entry("qa-pet")
            .unwrap()
            .reference_images
            .is_empty());
        let after = fs::read(store.root().join("pet-family.json")).unwrap();
        assert!(commit(&store, ids, true).is_err());
        assert_eq!(
            fs::read(store.root().join("pet-family.json")).unwrap(),
            after
        );
        assert!(path.is_file());
    }

    #[test]
    fn material_unlink_keeps_files_other_pet_and_ready_action_safety() {
        let store = fixture();
        let source = source(&store, "shared.png", [20, 30, 40, 255]);
        let original = fs::read(&source).unwrap();
        let mut family = store.read_value("pet-family.json").unwrap();
        family["pets"][0]["identity_image"] = json!("shared.png");
        family["pets"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"other-pet","identity_image":"shared.png","status":"ready"}));
        store.write_value("pet-family.json", &family).unwrap();
        content::unlink_pet_identity(&store, "qa-pet").unwrap();
        content::unlink_pet_identity(&store, "qa-pet").unwrap();
        assert_eq!(
            store.pet_entry("other-pet").unwrap().identity_image,
            "shared.png"
        );
        assert_eq!(fs::read(source).unwrap(), original);
        let settings = fs::read(store.root().join("desktop-pet-settings.json")).unwrap();
        content::unlink_draft_action(&store, "qa-pet", "waving").unwrap();
        content::unlink_draft_action(&store, "qa-pet", "waving").unwrap();
        assert_eq!(
            store.pet_entry("qa-pet").unwrap().draft_action_exclusions,
            vec!["waving"]
        );
        assert_eq!(
            fs::read(store.root().join("desktop-pet-settings.json")).unwrap(),
            settings
        );
        assert!(content::unlink_draft_action(&store, "other-pet", "waving").is_err());
    }

    #[test]
    fn material_contact_sheet_reads_registered_frames_without_resizing_or_writes() {
        let store = fixture();
        let path = store.root().join("family/qa-pet/atlas.png");
        let mut atlas = RgbaImage::new(1536, 1040);
        for frame in 0..6 {
            atlas.put_pixel(
                frame * 192 + 10,
                20,
                image::Rgba([100 + frame as u8, 0, 0, 255]),
            );
        }
        for frame in 0..4 {
            atlas.put_pixel(
                frame * 192 + 30,
                3 * 208 + 40,
                image::Rgba([0, 100 + frame as u8, 0, 255]),
            );
        }
        atlas.save(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let mut family = store.read_value("pet-family.json").unwrap();
        family["pets"][0]["status"] = json!("ready");
        family["pets"][0]["spritesheet"] = json!("family/qa-pet/atlas.png");
        family["pets"][0]["supported_actions"] = json!(["idle", "waving"]);
        store.write_value("pet-family.json", &family).unwrap();
        let (sheet, image) = contact_sheet(&store, "qa-pet").unwrap();
        assert_eq!(sheet.groups.len(), 2);
        assert_eq!(sheet.groups[0].frames.len(), 6);
        assert_eq!(sheet.groups[1].frames.len(), 4);
        assert_eq!(image.dimensions(), (1536, 416));
        assert_eq!(image.get_pixel(10, 20).0, [100, 0, 0, 255]);
        assert_eq!(image.get_pixel(30, 208 + 40).0, [0, 100, 0, 255]);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn chroma_key_despills_cyan_halo_clears_enclosed_holes_and_upscales_grid_frames() {
        let mut img = RgbaImage::from_pixel(32, 32, image::Rgba([0, 245, 250, 255]));
        // 实心环状主体（中间留青色封闭孔洞，外沿带青色溢色）
        for y in 6..26 {
            for x in 6..26 {
                img.put_pixel(x, y, image::Rgba([190, 140, 80, 255]));
            }
        }
        // 封闭青色孔洞
        for y in 13..19 {
            for x in 13..19 {
                img.put_pixel(x, y, image::Rgba([0, 250, 255, 255]));
            }
        }
        // 外沿带明显青色溢色的边缘像素
        img.put_pixel(6, 10, image::Rgba([100, 220, 225, 255]));

        let opts = ChromaKeyOptions {
            enabled: true,
            tolerance: 0.28,
            despill: true,
            feather: false,
            clear_enclosed_holes: true,
            target_rgb: None,
        };
        remove_chroma_key_background(&mut img, &opts).unwrap();
        assert_eq!(img.get_pixel(0, 0).0[3], 0);
        assert_eq!(img.get_pixel(15, 15).0[3], 0, "开启封闭孔洞清除时内部青色空洞应被移除");
        let edge = img.get_pixel(6, 10).0;
        assert!(edge[3] > 0 && edge[1] < 200 && edge[2] < 200, "边缘溢色应被 Chroma Despill 压低");

        // 2x2 网格小角色图开启 upscale_small 对齐标准体量
        let store = fixture();
        let grid_path = store.root().join("grid-2x2.png");
        let mut grid = RgbaImage::from_pixel(200, 200, image::Rgba([0, 255, 255, 255]));
        for cell in 0..3 {
            let cx = (cell % 2) * 100;
            let cy = (cell / 2) * 100;
            for y in (cy + 30)..(cy + 70) {
                for x in (cx + 35)..(cx + 65) {
                    grid.put_pixel(x, y, image::Rgba([220, 170, 90, 255]));
                }
            }
        }
        grid.save(&grid_path).unwrap();
        let candidates = prepare(&store, request("action", Some("custom:grid")), vec![grid_path]).unwrap();
        let tid = candidates[0].ticket_id.clone();
        let mut reg = tickets().lock().unwrap();
        let ticket = reg.get_mut(&tid).unwrap();
        let preview = normalize_with_options(
            &store,
            ticket,
            2,
            2,
            true,
            &ActionNormalizeOptions {
                chroma: None,
                upscale_small: true,
                frame_count: Some(3),
                frame_offsets: vec![[4, -2]],
            },
        )
        .unwrap();
        assert_eq!(preview.candidate.frames, 3);
        assert_eq!(preview.candidate.width, CELL_WIDTH as u32 * 3);
        assert_eq!(preview.candidate.height, CELL_HEIGHT as u32);
        let prepared = ticket.prepared.as_ref().unwrap();
        let (_, _, bw, bh) = alpha_bbox(&imageops::crop_imm(prepared, 0, 0, 192, 208).to_image()).unwrap();
        assert!(bw > 40 && bh > 50, "小角色图应被等比放大对齐体量而非缩成 30x40");
    }

    #[test]
    fn twelve_frame_extension_action_normalizes_and_commits_cleanly() {
        let store = fixture();
        let strip_path = store.root().join("ext-12-frames.png");
        let mut img = RgbaImage::from_pixel(12 * 64, 64, image::Rgba([0, 0, 0, 0]));
        for cell in 0..12_u32 {
            for y in 16..52 {
                for x in (cell * 64 + 16)..(cell * 64 + 48) {
                    img.put_pixel(x, y, image::Rgba([220, 150 + (cell as u8 * 4), 80, 255]));
                }
            }
        }
        img.save(&strip_path).unwrap();
        let candidates = prepare(&store, request("action", Some("custom:dance12")), vec![strip_path]).unwrap();
        let tid = candidates[0].ticket_id.clone();
        {
            let mut reg = tickets().lock().unwrap();
            let ticket = reg.get_mut(&tid).unwrap();
            let preview = normalize_with_options(&store, ticket, 1, 12, false, &ActionNormalizeOptions::default()).unwrap();
            assert_eq!(preview.candidate.frames, 12);
            assert_eq!(preview.candidate.width, CELL_WIDTH as u32 * 12);
        }
        let result = commit(&store, vec![tid], true).unwrap();
        let failure_msgs: Vec<&str> = result.failures.iter().map(|f| f.message.as_str()).collect();
        assert!(failure_msgs.is_empty(), "12帧扩展动作应能正常提交: {failure_msgs:?}");
        assert_eq!(result.imported.len(), 1);
        assert_eq!(result.imported[0].width, CELL_WIDTH as u32 * 12);
        assert_eq!(result.imported[0].height, CELL_HEIGHT as u32);
        let manifest = store.manifest(Some("qa-pet")).unwrap();
        let action = manifest.actions.iter().find(|a| a.id == "custom:dance12").unwrap();
        assert_eq!(action.frame_count, 12);
        let (sheet, canvas) = contact_sheet(&store, "qa-pet").unwrap();
        assert_eq!(sheet.groups.len(), 1);
        assert_eq!(sheet.groups[0].frames.len(), 12);
        assert_eq!(canvas.width(), CELL_WIDTH as u32 * 12);
    }
}
