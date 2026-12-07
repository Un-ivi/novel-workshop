//! v4.3：Android SAF（Storage Access Framework）文件桥接。
//!
//! Android 的系统文件选择器（tauri-plugin-dialog）返回 `content://` URI，
//! Rust 标准库无法直接打开，因此：
//! - 导入：通过 JNI 调 ContentResolver 把文件复制到应用临时目录，再交给现有导入命令；
//! - 导出：现有导出命令先写应用临时文件，再由本模块复制到用户选择的位置。
//! 桌面端不会收到 content:// URI，相关命令直接返回不支持。

use std::path::{Path, PathBuf};

const TMP_IMPORT_DIR: &str = "tmp-saf-import";
const TMP_EXPORT_DIR: &str = "tmp-saf-export";

fn err_msg(e: impl std::fmt::Display) -> String {
    format!("SAF 文件操作失败：{e}")
}

/// 只保留安全的文件名字符，防止把用户提供的名字拼进路径时越界
fn sanitize_name(raw: &str) -> String {
    let base = raw.rsplit(|c| c == '/' || c == '\\').next().unwrap_or(raw);
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let trimmed = cleaned.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() {
        "import.bin".to_string()
    } else {
        trimmed.to_string()
    }
}

/// URI 末段兜底当文件名（display name 查询失败时使用）
fn guess_uri_name(uri: &str) -> String {
    let seg = uri.rsplit('/').next().unwrap_or("import.bin");
    let seg = seg.split('?').next().unwrap_or(seg);
    if seg.is_empty() {
        "import.bin".to_string()
    } else {
        seg.to_string()
    }
}

fn fresh_dir(root: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).map_err(|e| format!("创建临时目录失败：{e}"))
}

/// 导入：把 content:// 内容落到应用临时目录，返回普通文件路径
#[tauri::command]
pub fn saf_import_temp(
    state: tauri::State<'_, crate::state::AppState>,
    uri: String,
) -> Result<String, String> {
    #[cfg(target_os = "android")]
    {
        let dir = state.data_dir().join(TMP_IMPORT_DIR);
        fresh_dir(&dir)?;
        let name = sanitize_name(
            &imp::display_name(&uri).unwrap_or_else(|| guess_uri_name(&uri)),
        );
        // 目录每次导入前已清空，直接用原文件名，UI 上更易辨认
        let dest = dir.join(name);
        imp::copy_uri_to_path(&uri, &dest)?;
        Ok(dest.to_string_lossy().into_owned())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (state, uri);
        Err("当前平台不支持 content:// 文件".into())
    }
}

/// 导出：在应用临时目录里准备一个可写路径（文件名供导出命令与扩展名使用）
#[tauri::command]
pub fn saf_export_temp(
    state: tauri::State<'_, crate::state::AppState>,
    file_name: String,
) -> Result<String, String> {
    let dir = state.data_dir().join(TMP_EXPORT_DIR);
    fresh_dir(&dir)?;
    let dest = dir.join(format!(
        "{}-{}",
        uuid::Uuid::new_v4().simple(),
        sanitize_name(&file_name)
    ));
    std::fs::File::create(&dest).map_err(|e| format!("创建临时文件失败：{e}"))?;
    Ok(dest.to_string_lossy().into_owned())
}

/// 导出：把临时文件内容复制进用户通过 SAF 选择的位置，成功后删除临时文件
#[tauri::command]
pub fn saf_publish_temp(uri: String, src: String) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        imp::copy_path_to_uri(Path::new(&src), &uri)?;
        let _ = std::fs::remove_file(&src);
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (uri, src);
        Err("当前平台不支持 content:// 文件".into())
    }
}

/// 清理导出临时文件（仅允许删除应用临时目录内的文件）
#[tauri::command]
pub fn saf_cleanup_temp(
    state: tauri::State<'_, crate::state::AppState>,
    path: String,
) -> Result<(), String> {
    let root: PathBuf = state.data_dir().join(TMP_EXPORT_DIR);
    let p = PathBuf::from(&path);
    if p.starts_with(&root) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

#[cfg(target_os = "android")]
mod imp {
    use super::*;
    use jni::objects::{JByteArray, JObject, JString, JValue};
    use jni::JavaVM;
    use std::fs::File;
    use std::io::{Read, Write};

    const CHUNK: i32 = 64 * 1024;

    fn with_ctx<T>(
        f: impl for<'a> FnOnce(&mut jni::JNIEnv<'a>, &JObject<'a>) -> Result<T, String>,
    ) -> Result<T, String> {
        let ctx = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(err_msg)?;
        let mut env = vm.attach_current_thread().map_err(err_msg)?;
        // ndk-context 持有全局引用，这里只借用，不负责释放
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };
        f(&mut env, &context)
    }

    fn parse_uri<'local>(env: &mut jni::JNIEnv<'local>, uri: &str) -> Result<JObject<'local>, String> {
        let class = env.find_class("android/net/Uri").map_err(err_msg)?;
        let s = JObject::from(env.new_string(uri).map_err(err_msg)?);
        env.call_static_method(
            &class,
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[JValue::Object(&s)],
        )
        .map_err(err_msg)?
        .l()
        .map_err(err_msg)
    }

    fn resolver<'local>(
        env: &mut jni::JNIEnv<'local>,
        ctx: &JObject<'local>,
    ) -> Result<JObject<'local>, String> {
        env.call_method(
            ctx,
            "getContentResolver",
            "()Landroid/content/ContentResolver;",
            &[],
        )
        .map_err(err_msg)?
        .l()
        .map_err(err_msg)
    }

    fn close_quietly(env: &mut jni::JNIEnv<'_>, obj: &JObject<'_>) {
        let _ = env.call_method(obj, "close", "()V", &[]);
    }

    /// 按块读取 InputStream，避免整个文件进内存
    fn drain_stream(
        env: &mut jni::JNIEnv<'_>,
        stream: &JObject<'_>,
        mut sink: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let buf = JObject::from(env.new_byte_array(CHUNK).map_err(err_msg)?);
        loop {
            let n = env
                .call_method(stream, "read", "([B)I", &[JValue::Object(&buf)])
                .map_err(err_msg)?
                .i()
                .map_err(err_msg)?;
            if n < 0 {
                break;
            }
            if n == 0 {
                continue;
            }
            let mut tmp = vec![0i8; n as usize];
            let arr: &JByteArray = (&buf).into();
            env.get_byte_array_region(arr, 0, &mut tmp)
                .map_err(err_msg)?;
            let bytes: Vec<u8> = tmp.iter().map(|&b| b as u8).collect();
            sink(&bytes)?;
        }
        Ok(())
    }

    /// content:// → 本地文件
    pub fn copy_uri_to_path(uri: &str, dest: &Path) -> Result<(), String> {
        with_ctx(|env, ctx| {
            let resolver = resolver(env, ctx)?;
            let uri_obj = parse_uri(env, uri)?;
            let stream = env
                .call_method(
                    &resolver,
                    "openInputStream",
                    "(Landroid/net/Uri;)Ljava/io/InputStream;",
                    &[JValue::Object(&uri_obj)],
                )
                .map_err(err_msg)?
                .l()
                .map_err(err_msg)?;
            if stream.is_null() {
                return Err("无法读取所选文件（权限被拒绝）".into());
            }
            let mut file = File::create(dest).map_err(|e| format!("创建临时文件失败：{e}"))?;
            let r = drain_stream(env, &stream, |chunk| {
                file.write_all(chunk)
                    .map_err(|e| format!("写入临时文件失败：{e}"))
            });
            close_quietly(env, &stream);
            r
        })
    }

    /// 本地文件 → content://
    pub fn copy_path_to_uri(src: &Path, uri: &str) -> Result<(), String> {
        let mut file = File::open(src).map_err(|e| format!("读取导出文件失败：{e}"))?;
        with_ctx(|env, ctx| {
            let resolver = resolver(env, ctx)?;
            let uri_obj = parse_uri(env, uri)?;
            // "wt"：截断写入，避免旧内容残留
            let mode = JObject::from(env.new_string("wt").map_err(err_msg)?);
            let stream = env
                .call_method(
                    &resolver,
                    "openOutputStream",
                    "(Landroid/net/Uri;Ljava/lang/String;)Ljava/io/OutputStream;",
                    &[JValue::Object(&uri_obj), JValue::Object(&mode)],
                )
                .map_err(err_msg)?
                .l()
                .map_err(err_msg)?;
            if stream.is_null() {
                return Err("无法写入所选位置（权限被拒绝）".into());
            }
            let r = (|| -> Result<(), String> {
                let mut buf = vec![0u8; CHUNK as usize];
                loop {
                    let n = file
                        .read(&mut buf)
                        .map_err(|e| format!("读取导出文件失败：{e}"))?;
                    if n == 0 {
                        break;
                    }
                    let arr = env.byte_array_from_slice(&buf[..n]).map_err(err_msg)?;
                    env.call_method(
                        &stream,
                        "write",
                        "([B)V",
                        &[JValue::Object(&JObject::from(arr))],
                    )
                    .map_err(err_msg)?;
                }
                env.call_method(&stream, "flush", "()V", &[]).map_err(err_msg)?;
                Ok(())
            })();
            close_quietly(env, &stream);
            r
        })
    }

    /// 读取 SAF 文件的显示名（取不到返回 None）
    pub fn display_name(uri: &str) -> Option<String> {
        with_ctx(|env, ctx| {
            let resolver = resolver(env, ctx)?;
            let uri_obj = parse_uri(env, uri)?;
            let proj = env
                .new_object_array(1, "java/lang/String", JObject::null())
                .map_err(err_msg)?;
            let col = env.new_string("_display_name").map_err(err_msg)?;
            env.set_object_array_element(&proj, 0, &col)
                .map_err(err_msg)?;
            let null = JObject::null();
            let cursor = env
                .call_method(
                    &resolver,
                    "query",
                    "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
                    &[
                        JValue::Object(&uri_obj),
                        JValue::Object(&JObject::from(proj)),
                        JValue::Object(&null),
                        JValue::Object(&null),
                        JValue::Object(&null),
                    ],
                )
                .map_err(err_msg)?
                .l()
                .map_err(err_msg)?;
            if cursor.is_null() {
                return Err(String::new());
            }
            let moved = env
                .call_method(&cursor, "moveToFirst", "()Z", &[])
                .map_err(err_msg)?
                .z()
                .map_err(err_msg)?;
            if !moved {
                close_quietly(env, &cursor);
                return Err(String::new());
            }
            let idx = env
                .call_method(
                    &cursor,
                    "getColumnIndex",
                    "(Ljava/lang/String;)I",
                    &[JValue::Object(&JObject::from(col))],
                )
                .map_err(err_msg)?
                .i()
                .map_err(err_msg)?;
            let mut name = None;
            if idx >= 0 {
                let obj = env
                    .call_method(
                        &cursor,
                        "getString",
                        "(I)Ljava/lang/String;",
                        &[JValue::Int(idx)],
                    )
                    .map_err(err_msg)?
                    .l()
                    .map_err(err_msg)?;
                if !obj.is_null() {
                    if let Ok(js) = env.get_string(&JString::from(obj)) {
                        name = Some(js.to_string_lossy().into_owned());
                    }
                }
            }
            close_quietly(env, &cursor);
            match name {
                Some(n) if !n.trim().is_empty() => Ok(n),
                _ => Err(String::new()),
            }
        })
        .ok()
    }
}
