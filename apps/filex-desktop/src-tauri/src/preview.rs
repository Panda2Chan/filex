//! 安全文件预览（图片 Base64 + 超大文本 16KB 截断预览）与跨平台原生回收站模块

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use filex_protocol::FilePreview;

const MAX_IMAGE_PREVIEW_BYTES: u64 = 6 * 1024 * 1024;
const MAX_TEXT_PREVIEW_BYTES: usize = 16 * 1024;
const MAX_PREVIEW_LINES: usize = 140;

pub fn build_file_preview(path: &Path) -> Result<FilePreview, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("无法读取文件信息: {e}"))?;
    let path_str = path.to_string_lossy().into_owned();

    if meta.is_dir() {
        return Ok(FilePreview {
            path: path_str,
            kind: "directory".into(),
            language: None,
            content: String::new(),
            truncated: false,
            total_bytes: 0,
            line_count: 0,
        });
    }

    let total_bytes = meta.len();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase());

    // 1. 图片预览：限制 6MB 内转 Data URI
    if let Some(mime) = ext.as_deref().and_then(image_mime_for_ext) {
        if total_bytes > MAX_IMAGE_PREVIEW_BYTES {
            return Ok(FilePreview {
                path: path_str,
                kind: "binary".into(),
                language: Some("image".into()),
                content: "图片超过 6 MB，为保持零延迟已跳过内联预览（按 Enter 直接打开查看）"
                    .into(),
                truncated: true,
                total_bytes,
                line_count: 0,
            });
        }
        let bytes = std::fs::read(path).map_err(|e| format!("读取图片失败: {e}"))?;
        let data_uri = format!("data:{mime};base64,{}", base64_encode(&bytes));
        return Ok(FilePreview {
            path: path_str,
            kind: "image".into(),
            language: ext,
            content: data_uri,
            truncated: false,
            total_bytes,
            line_count: 0,
        });
    }

    // 2. 常见二进制扩展名快速跳过，避免读取无意义乱码
    if ext.as_deref().map(is_known_binary_ext).unwrap_or(false) {
        return Ok(FilePreview {
            path: path_str,
            kind: "binary".into(),
            language: ext,
            content: "二进制文件，按 Enter 使用系统默认程序打开".into(),
            truncated: false,
            total_bytes,
            line_count: 0,
        });
    }

    // 3. 安全读取前 16KB 做文本/代码/JSON 预览（对 GB 级大日志也能 <1ms 返回）
    let mut file = File::open(path).map_err(|e| format!("打开文件失败: {e}"))?;
    let to_read = (total_bytes as usize).min(MAX_TEXT_PREVIEW_BYTES);
    let mut buf = vec![0u8; to_read];
    let n = file.read(&mut buf).map_err(|e| format!("读取文件失败: {e}"))?;
    buf.truncate(n);

    // 前 512 字节含 NUL 字节视为二进制
    if buf.iter().take(512).any(|&b| b == 0) {
        return Ok(FilePreview {
            path: path_str,
            kind: "binary".into(),
            language: ext,
            content: "检测到二进制内容，按 Enter 使用默认应用打开".into(),
            truncated: false,
            total_bytes,
            line_count: 0,
        });
    }

    let mut text = String::from_utf8_lossy(&buf).into_owned();
    let mut truncated = (n as u64) < total_bytes;

    // 完整读取的 JSON 文件自动美化缩进
    if !truncated && ext.as_deref() == Some("json") {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                text = pretty;
            }
        }
    }

    let lines: Vec<&str> = text.lines().collect();
    let line_count = lines.len();
    if line_count > MAX_PREVIEW_LINES {
        text = lines[..MAX_PREVIEW_LINES].join("\n");
        truncated = true;
    }

    Ok(FilePreview {
        path: path_str,
        kind: "text".into(),
        language: ext,
        content: text,
        truncated,
        total_bytes,
        line_count,
    })
}

/// 将文件或目录安全移入操作系统回收站 / 废纸篓（禁止删除根目录与盘符根）
pub fn move_to_system_trash(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("目标路径不存在: {}", path.display()));
    }
    // 严格防止误删磁盘根目录或系统盘根
    if path.parent().is_none() {
        return Err("安全拦截：禁止将根目录移入回收站".into());
    }

    #[cfg(target_os = "macos")]
    {
        let status = Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "tell application \"Finder\" to delete POSIX file (item 1 of argv)",
                "-e",
                "end run",
                "--",
            ])
            .arg(path)
            .status()
            .map_err(|e| format!("调用 macOS 废纸篓失败: {e}"))?;
        if !status.success() {
            return Err("Finder 移入废纸篓未完成（可能需要授予 Finder 自动化权限）".into());
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        let escaped = path.to_string_lossy().replace('\'', "''");
        let ps_cmd = if path.is_dir() {
            format!(
                "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory('{escaped}', 'OnlyErrorDialogs', 'SendToRecycleBin')"
            )
        } else {
            format!(
                "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{escaped}', 'OnlyErrorDialogs', 'SendToRecycleBin')"
            )
        };
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &ps_cmd])
            .status()
            .map_err(|e| format!("调用 Windows 回收站失败: {e}"))?;
        if !status.success() {
            return Err("移入 Windows 回收站失败（文件可能被其他进程占用或权限不足）".into());
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err("当前平台暂未接入系统回收站接口".into())
    }
}

fn image_mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn is_known_binary_ext(ext: &str) -> bool {
    matches!(
        ext,
        "exe"
            | "dll"
            | "so"
            | "dylib"
            | "msi"
            | "dmg"
            | "pkg"
            | "zip"
            | "7z"
            | "rar"
            | "tar"
            | "gz"
            | "xz"
            | "mp4"
            | "mkv"
            | "mov"
            | "avi"
            | "mp3"
            | "flac"
            | "wav"
            | "pdf"
            | "docx"
            | "xlsx"
            | "pptx"
            | "db"
            | "sqlite"
            | "bin"
            | "iso"
            | "rlib"
            | "o"
            | "a"
            | "class"
            | "wasm"
    )
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
