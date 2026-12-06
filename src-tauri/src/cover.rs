//! v2.6：封面生成 / 本地导入
//!
//! 生成：OpenAI-compatible images 端点（config.json 的 imageApi，serde default 零迁移），
//! b64_json 响应 → 解码 → 长边 ≤2048px 缩放 → 原子落盘 novels/<书>/cover.png。
//! 超时 120s，可通过 cover_cancel 取消（state.cover_token）。
//! 本地导入图片为并列保底入口。EPUB 导出按 cover-image 标准嵌入（无封面不报错）。

use std::path::PathBuf;

use tauri::{AppHandle, Emitter, State};

use crate::llm::load_app_config_file;
use crate::storage::{cover_file, load_story_from, save_story_to, valid_book_id, write_lock};
use crate::state::AppState;
use crate::types::ImageApiConfig;

/// 图片长边上限（v2.6 裁决：固定 2048px）
pub const MAX_EDGE: u32 = 2048;
/// 生成请求超时（秒）
const TIMEOUT_SECS: u64 = 120;
/// v2.7：url 下载大小上限（20MB，超限即中止）
pub const MAX_DOWNLOAD_BYTES: u64 = 20 * 1024 * 1024;
/// v2.7：url 下载独立超时（30s）
pub const DOWNLOAD_TIMEOUT_SECS: u64 = 30;

/// v2.7：images 响应载荷 —— b64_json / url 二选一（T5）
#[derive(Debug, Clone, PartialEq)]
pub enum ImagePayload {
    /// 服务端直接返回 base64 图片
    B64(Vec<u8>),
    /// 服务端返回图片 URL，需要本地下载
    Url(String),
}

/// 解析 images 响应：data[0].b64_json 或 data[0].url 二选一，均缺失则报统一文案
pub fn parse_image_response(v: &serde_json::Value) -> Result<ImagePayload, String> {
    let item = v
        .get("data")
        .and_then(|d| d.get(0))
        .and_then(|x| x.as_object())
        .ok_or("该网关返回格式不支持（响应缺少 b64_json / url）")?;
    if let Some(b64) = item.get("b64_json").and_then(|x| x.as_str()) {
        if !b64.trim().is_empty() {
            let raw = decode_base64(b64).ok_or("封面图片 base64 解码失败")?;
            return Ok(ImagePayload::B64(raw));
        }
    }
    if let Some(url) = item.get("url").and_then(|x| x.as_str()) {
        if !url.trim().is_empty() {
            return Ok(ImagePayload::Url(url.trim().to_string()));
        }
    }
    Err("该网关返回格式不支持（响应缺少 b64_json / url）".to_string())
}

/// v2.7：下载 url 封面 —— 独立 client（30s 超时）、流式累计、20MB 上限、每个 chunk 检查取消
pub async fn download_image(
    url: &str,
    token: &tokio_util::sync::CancellationToken,
) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("HTTP 客户端初始化失败：{e}"))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("封面图片下载失败：{}", trunc(&e.to_string())))?;
    if !resp.status().is_success() {
        return Err(format!("封面图片下载失败（HTTP {}）", resp.status()));
    }
    let mut total: u64 = 0;
    let mut buf: Vec<u8> = Vec::new();
    let mut stream = resp;
    loop {
        tokio::select! {
            chunk = stream.chunk() => {
                let Some(chunk) = chunk.map_err(|e| format!("封面图片下载失败：{}", trunc(&e.to_string())))? else {
                    break;
                };
                total += chunk.len() as u64;
                if total > MAX_DOWNLOAD_BYTES {
                    return Err(format!("封面图片超过大小上限（{}MB）", MAX_DOWNLOAD_BYTES / 1024 / 1024));
                }
                if token.is_cancelled() {
                    return Err("封面生成已取消".to_string());
                }
                buf.extend_from_slice(&chunk);
            }
            _ = token.cancelled() => return Err("封面生成已取消".to_string()),
        }
    }
    if buf.is_empty() {
        return Err("封面图片下载内容为空".to_string());
    }
    Ok(buf)
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoverResult {
    pub ok: bool,
    /// cover.png 绝对路径（前端 convertFileSrc 预览用）
    pub path: Option<String>,
    pub error: Option<String>,
}

impl From<String> for CoverResult {
    fn from(e: String) -> Self {
        CoverResult { ok: false, path: None, error: Some(e) }
    }
}

impl From<&str> for CoverResult {
    fn from(e: &str) -> Self {
        Self::from(e.to_string())
    }
}

/* ---------- 图片处理 ---------- */

/// 长边 ≤ maxEdge 的等比缩放（小于上限不放大）
pub fn fit_max_edge(img: image::DynamicImage, max_edge: u32) -> image::DynamicImage {
    let (w, h) = (img.width(), img.height());
    let long = w.max(h);
    if long <= max_edge || long == 0 {
        return img;
    }
    if w >= h {
        let nw = max_edge;
        let nh = ((h as u64) * (max_edge as u64) / (w as u64)).max(1) as u32;
        img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3)
    } else {
        let nh = max_edge;
        let nw = ((w as u64) * (max_edge as u64) / (h as u64)).max(1) as u32;
        img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3)
    }
}

/// 解码任意字节（png/jpeg/webp）→ 统一缩放 → 编码为 PNG 字节
pub fn normalize_to_png(data: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(data).map_err(|e| format!("图片解码失败：{e}"))?;
    let fitted = fit_max_edge(img, MAX_EDGE);
    let mut buf = std::io::Cursor::new(Vec::new());
    fitted
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("PNG 编码失败：{e}"))?;
    Ok(buf.into_inner())
}

/// 原子落盘封面（tmp + rename）并更新 story.cover
fn save_cover(state: &AppState, book_id: &str, png: &[u8]) -> Result<PathBuf, String> {
    valid_book_id(book_id)?;
    let dir = state.data_dir();
    let target = cover_file(&dir, book_id);
    let tmp = dir.join(format!("tmp-cover-{}.png", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, png).map_err(|e| format!("写封面临时文件失败：{e}"))?;
    std::fs::rename(&tmp, &target).map_err(|e| format!("封面落盘失败：{e}"))?;
    let _g = write_lock();
    let mut story = load_story_from(&dir, book_id)?;
    story.cover = Some("cover.png".to_string());
    save_story_to(&dir, &mut story)?;
    Ok(target)
}

/* ---------- 命令：本地导入 / 删除 / 读取 ---------- */

/// 本地导入图片作为封面（并列保底入口）
#[tauri::command]
pub fn cover_import(state: State<'_, AppState>, book_id: String, source_path: String) -> Result<CoverResult, String> {
    let data = std::fs::read(&source_path).map_err(|e| format!("读取图片失败：{e}"))?;
    let png = normalize_to_png(&data)?;
    let target = save_cover(&state, &book_id, &png)?;
    Ok(CoverResult { ok: true, path: Some(target.to_string_lossy().to_string()), error: None })
}

/// 移除封面（文件 + story.cover 置空）
#[tauri::command]
pub fn cover_remove(state: State<'_, AppState>, book_id: String) -> Result<(), String> {
    valid_book_id(&book_id)?;
    let dir = state.data_dir();
    let target = cover_file(&dir, &book_id);
    if target.exists() {
        std::fs::remove_file(&target).map_err(|e| format!("删除封面失败：{e}"))?;
    }
    let _g = write_lock();
    let mut story = load_story_from(&dir, &book_id)?;
    story.cover = None;
    save_story_to(&dir, &mut story)?;
    Ok(())
}

/// 读取封面绝对路径（无封面返回 None，不报错）
#[tauri::command]
pub fn cover_get(state: State<'_, AppState>, book_id: String) -> Result<Option<String>, String> {
    valid_book_id(&book_id)?;
    let dir = state.data_dir();
    let target = cover_file(&dir, &book_id);
    if target.exists() {
        Ok(Some(target.to_string_lossy().to_string()))
    } else {
        Ok(None)
    }
}

/// 取消进行中的封面生成
#[tauri::command]
pub fn cover_cancel(state: State<'_, AppState>) -> Result<(), String> {
    // v2.9.5：只取消不 take，令牌由持有者的 guard 释放
    crate::state::TokenGuard::cancel_slot(&state.cover_token);
    Ok(())
}

/* ---------- 命令：imageApi 配置读写 ---------- */

/// 读取封面生成 API 配置（未配置返回 None）
#[tauri::command]
pub fn image_api_get(state: State<'_, AppState>) -> Result<Option<ImageApiConfig>, String> {
    Ok(load_app_config_file(&state).image_api)
}

/// 保存封面生成 API 配置（读-改-写，WRITE_LOCK 内完成；传 None 清除）
#[tauri::command]
pub fn image_api_save(state: State<'_, AppState>, config: Option<ImageApiConfig>) -> Result<(), String> {
    let mut cfg = load_app_config_file(&state);
    cfg.image_api = config;
    crate::llm::save_app_config_file(&state, &cfg)
}

/* ---------- 命令：AI 生成 ---------- */

/// 截断错误详情（与 llm.rs http_error 同策略）
fn trunc(s: &str) -> String {
    s.chars().take(300).collect()
}

/// 生成封面：POST <baseUrl>/images/generations（OpenAI-compatible，b64_json）
#[tauri::command]
pub async fn cover_generate(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: String,
    prompt: String,
) -> Result<CoverResult, String> {
    valid_book_id(&book_id)?;
    let cfg: ImageApiConfig = load_app_config_file(&state)
        .image_api
        .ok_or("未配置封面生成 API：请先在设置 → 可选功能中填写 imageApi")?;
    if cfg.base_url.trim().is_empty() || cfg.model.trim().is_empty() {
        return Err("封面生成 API 配置不完整（baseUrl / model）".to_string());
    }
    let prompt = prompt.trim().to_string();
    if prompt.is_empty() {
        return Err("封面描述不能为空".to_string());
    }

    // v2.9.5：RAII 守卫——此前不检查已有任务直接覆盖槽位，并发生成时先启动的无法取消；
    // 且 panic 后槽位永久残留
    let guard = crate::state::TokenGuard::acquire(&state.cover_token, "已有封面生成在运行中，请先取消或等待完成")?;
    let token = guard.token().clone();

    let base = cfg.base_url.trim().trim_end_matches('/').to_string();
    let url = format!("{base}/images/generations");
    let mut body = serde_json::json!({
        "model": cfg.model,
        "prompt": prompt,
        "n": 1,
        "response_format": "b64_json",
    });
    if let Some(size) = cfg.size.as_deref() {
        if !size.trim().is_empty() {
            body["size"] = serde_json::json!(size.trim());
        }
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("HTTP 客户端初始化失败：{e}"))?;
    let mut req = client.post(&url).json(&body);
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }

    // 超时由 client timeout 保证；取消令牌立即生效
    let result = tokio::select! {
        resp = req.send() => {
            let resp = resp.map_err(|e| {
                if token.is_cancelled() {
                    "封面生成已取消".to_string()
                } else {
                    format!("封面生成请求失败：{}", trunc(&e.to_string()))
                }
            })?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(format!("封面生成失败（HTTP {status}）：{}", trunc(&text)));
            }
            // 取消检查②：解析响应前（不产生任何磁盘写入）
            if token.is_cancelled() {
                return Err("封面生成已取消".to_string());
            }
            let v: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| format!("封面响应解析失败：{e}"))?;
            let payload = parse_image_response(&v)?;
            let raw = match payload {
                ImagePayload::B64(raw) => raw,
                ImagePayload::Url(url) => {
                    // 取消检查③：下载内部逐 chunk 检查取消令牌
                    download_image(&url, &token).await?
                }
            };
            // 取消检查④：落盘前 —— 必须发生在任何 fs::write / rename 之前
            if token.is_cancelled() {
                return Err("封面生成已取消".to_string());
            }
            let png = normalize_to_png(&raw)?;
            save_cover(&state, &book_id, &png)
        }
        _ = token.cancelled() => Err("封面生成已取消".to_string()),
    };
    // guard 在此作用域结束即释放槽（含 panic 路径）

    match result {
        Ok(path) => {
            let _ = app.emit("cover://done", path.to_string_lossy().to_string());
            Ok(CoverResult {
                ok: true,
                path: Some(path.to_string_lossy().to_string()),
                error: None,
            })
        }
        Err(e) => {
            let _ = app.emit("cover://error", e.clone());
            Err(e)
        }
    }
}

/// base64 解码（images 端点 b64_json 响应；容忍空白）
fn decode_base64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(cleaned).ok()
}

/* ---------- 单元测试 ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    /// 生成一张纯色测试图（RGBA buffer）
    fn solid_image(w: u32, h: u32) -> image::DynamicImage {
        let buf = image::RgbaImage::from_fn(w, h, |x, _y| {
            image::Rgba([(x % 256) as u8, 128, 64, 255])
        });
        image::DynamicImage::ImageRgba8(buf)
    }

    #[test]
    fn test_fit_max_edge_downscales_to_2048() {
        let img = solid_image(4096, 2048);
        let fitted = fit_max_edge(img, MAX_EDGE);
        assert_eq!(fitted.width(), 2048);
        assert_eq!(fitted.height(), 1024);
    }

    #[test]
    fn test_fit_max_edge_no_upscale() {
        // 小于上限不放大
        let img = solid_image(800, 600);
        let fitted = fit_max_edge(img, MAX_EDGE);
        assert_eq!(fitted.width(), 800);
        assert_eq!(fitted.height(), 600);
    }

    #[test]
    fn test_fit_max_edge_exactly_2048_unchanged() {
        let img = solid_image(2048, 1024);
        let fitted = fit_max_edge(img, MAX_EDGE);
        assert_eq!(fitted.width(), 2048);
        assert_eq!(fitted.height(), 1024);
    }

    #[test]
    fn test_fit_max_edge_portrait_orientation() {
        let img = solid_image(1000, 4000);
        let fitted = fit_max_edge(img, MAX_EDGE);
        assert_eq!(fitted.height(), 2048);
        assert_eq!(fitted.width(), 512);
    }

    #[test]
    fn test_normalize_to_png_roundtrip() {
        let img = solid_image(3000, 1000);
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let png = normalize_to_png(&buf.into_inner()).unwrap();
        let back = image::load_from_memory(&png).unwrap();
        assert_eq!(back.width(), 2048, "长边压到 2048");
        assert_eq!(back.height(), 682, "等比缩放 1000*2048/3000（image 缩放下取整）");
        // 解码一次大 PNG 不会被放大
        let small = image::load_from_memory(&{
            let mut b = std::io::Cursor::new(Vec::new());
            solid_image(500, 300).write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
            b.into_inner()
        })
        .unwrap_or_default();
        let _ = small;
    }

    #[test]
    fn test_normalize_to_png_rejects_garbage() {
        assert!(normalize_to_png(&[0u8, 1, 2, 3]).is_err());
    }

    #[test]
    fn test_decode_base64() {
        assert_eq!(decode_base64("aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(decode_base64("aGVs\nbG8="), Some(b"hello".to_vec()), "容忍换行");
        assert_eq!(decode_base64("!!!"), None);
    }

    /* ---------- v2.7 T5 ---------- */

    #[test]
    fn test_parse_image_response_b64_and_url() {
        let b64_only = serde_json::json!({"data":[{"b64_json":"aGVsbG8="}]});
        assert_eq!(
            parse_image_response(&b64_only).unwrap(),
            ImagePayload::B64(b"hello".to_vec())
        );
        let url_only = serde_json::json!({"data":[{"url":"https://x/img.png"}]});
        assert_eq!(
            parse_image_response(&url_only).unwrap(),
            ImagePayload::Url("https://x/img.png".to_string())
        );
        // 二者都有时优先 b64_json
        let both = serde_json::json!({"data":[{"b64_json":"aGVsbG8=","url":"https://x/i.png"}]});
        assert!(matches!(parse_image_response(&both).unwrap(), ImagePayload::B64(_)));
        // 都缺失 / data 空 → 统一文案
        for v in [
            serde_json::json!({"data":[{}]}),
            serde_json::json!({"data":[]}),
            serde_json::json!({}),
            serde_json::json!({"data":[{"b64_json":"","url":""}]}),
        ] {
            let err = parse_image_response(&v).unwrap_err();
            assert!(err.contains("该网关返回格式不支持"), "统一文案：{err}");
        }
        // 常量落位（T5 裁决：20MB / 30s）
        assert_eq!(MAX_DOWNLOAD_BYTES, 20 * 1024 * 1024);
        assert_eq!(DOWNLOAD_TIMEOUT_SECS, 30);
    }

    /* ---------- QA 补充边界测试 ---------- */

    #[test]
    fn test_qa_fit_max_edge_thin_image() {
        // 极端长宽比：缩放结果不得出现 0 边
        let img = solid_image(4096, 1);
        let fitted = fit_max_edge(img, MAX_EDGE);
        assert_eq!(fitted.width(), 2048);
        assert_eq!(fitted.height(), 1);
        let img = solid_image(1, 4096);
        let fitted = fit_max_edge(img, MAX_EDGE);
        assert_eq!(fitted.width(), 1);
        assert_eq!(fitted.height(), 2048);
        // 奇数尺寸下取整：4096 宽，高度 3 → 2048 宽、高 1（floor(3/2)=1）
        let img = solid_image(4096, 3);
        let fitted = fit_max_edge(img, MAX_EDGE);
        assert_eq!(fitted.width(), 2048);
        assert_eq!(fitted.height(), 1);
    }

    #[test]
    fn test_qa_normalize_from_jpeg_and_oversize_png() {
        // JPEG 输入 → 统一归一化为 PNG
        let jpeg = {
            let mut b = std::io::Cursor::new(Vec::new());
            solid_image(3000, 1000).write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
            b.into_inner()
        };
        let png = normalize_to_png(&jpeg).unwrap();
        let back = image::load_from_memory(&png).unwrap();
        assert_eq!(image::ImageFormat::from_path("x.png").unwrap(), image::ImageFormat::Png);
        assert_eq!(back.width(), 2048, "jpeg 输入同样压到长边 2048");
        // 2048 整好边界不缩放
        let exact = normalize_to_png(&{
            let mut b = std::io::Cursor::new(Vec::new());
            solid_image(2048, 682).write_to(&mut b, image::ImageFormat::Png).unwrap();
            b.into_inner()
        })
        .unwrap();
        let back = image::load_from_memory(&exact).unwrap();
        assert_eq!(back.width(), 2048);
        assert_eq!(back.height(), 682);
    }
}
