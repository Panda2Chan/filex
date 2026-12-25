//! 纯 Rust Windows `.lnk` (Shell Link Binary File Format / MS-SHLLINK) 解析器
//!
//! 无需初始化 COM STA 线程，全平台均可直接编译与单元测试，用于从 Windows 开始菜单和桌面
//! 快捷方式中精准提取真实主启动 `.exe` 路径、命令行参数与工作目录。

use std::path::{Path, PathBuf};

const HEADER_SIZE: u32 = 0x0000_004C;
/// ShellLink CLSID: {00021401-0000-0000-C000-000000000046}
const SHELL_LINK_CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x46,
];

const FLAG_HAS_LINK_TARGET_ID_LIST: u32 = 1 << 0;
const FLAG_HAS_LINK_INFO: u32 = 1 << 1;
const FLAG_HAS_NAME: u32 = 1 << 2;
const FLAG_HAS_RELATIVE_PATH: u32 = 1 << 3;
const FLAG_HAS_WORKING_DIR: u32 = 1 << 4;
const FLAG_HAS_ARGUMENTS: u32 = 1 << 5;
const FLAG_HAS_ICON_LOCATION: u32 = 1 << 6;
const FLAG_IS_UNICODE: u32 = 1 << 7;

const LINK_INFO_VOLUME_ID_AND_LOCAL_BASE_PATH: u32 = 1 << 0;

/// `.lnk` 快捷方式解析结果
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedShortcut {
    pub target_path: Option<String>,
    pub relative_path: Option<String>,
    pub working_dir: Option<String>,
    pub arguments: Option<String>,
    pub icon_location: Option<String>,
}

/// 从磁盘文件读取并解析 `.lnk`
pub fn parse_lnk_file(path: &Path) -> Option<ParsedShortcut> {
    let bytes = std::fs::read(path).ok()?;
    let mut parsed = parse_lnk_bytes(&bytes)?;

    if let Some(ref target) = parsed.target_path {
        if target.contains('%') {
            parsed.target_path = Some(expand_env_vars(target));
        }
    }

    // 回退 1：若 LinkInfo 缺失或目标路径不存在（如非中文系统编码受损），尝试通过 Unicode 相对路径解析
    let target_missing = parsed
        .target_path
        .as_deref()
        .map(|t| !Path::new(t).exists())
        .unwrap_or(true);
    if target_missing {
        if let (Some(lnk_dir), Some(rel)) = (path.parent(), parsed.relative_path.as_deref()) {
            let candidate = lnk_dir.join(rel);
            if candidate.exists() {
                let resolved = std::fs::canonicalize(&candidate).unwrap_or(candidate);
                parsed.target_path = Some(strip_verbatim_prefix(resolved));
            }
        }
    }

    // 回退 2：若仍不存在，但 WorkingDir（UTF-16LE）+ 目标文件名真实存在，则恢复完整 Unicode 路径
    let target_still_missing = parsed
        .target_path
        .as_deref()
        .map(|t| !Path::new(t).exists())
        .unwrap_or(true);
    if target_still_missing {
        if let (Some(wdir), Some(old_target)) =
            (parsed.working_dir.as_deref(), parsed.target_path.as_deref())
        {
            if let Some(fname) = Path::new(old_target).file_name() {
                let candidate = Path::new(wdir).join(fname);
                if candidate.exists() {
                    parsed.target_path = Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
    }

    Some(parsed)
}

/// 从原始字节流解析 `.lnk` 文件
pub fn parse_lnk_bytes(data: &[u8]) -> Option<ParsedShortcut> {
    if data.len() < HEADER_SIZE as usize {
        return None;
    }
    if read_u32_le(data, 0)? != HEADER_SIZE {
        return None;
    }
    if data[4..20] != SHELL_LINK_CLSID {
        return None;
    }

    let flags = read_u32_le(data, 20)?;
    let is_unicode = (flags & FLAG_IS_UNICODE) != 0;
    let mut cursor = HEADER_SIZE as usize;

    // 1. 跳过可选的 LinkTargetIDList
    if (flags & FLAG_HAS_LINK_TARGET_ID_LIST) != 0 {
        let id_list_size = read_u16_le(data, cursor)? as usize;
        cursor = cursor.checked_add(2)?.checked_add(id_list_size)?;
        if cursor > data.len() {
            return None;
        }
    }

    let mut out = ParsedShortcut::default();

    // 2. 解析可选的 LinkInfo，抽取 LocalBasePath / LocalBasePathUnicode + CommonPathSuffix
    if (flags & FLAG_HAS_LINK_INFO) != 0 {
        let link_info_size = read_u32_le(data, cursor)? as usize;
        let end = cursor.checked_add(link_info_size)?;
        if link_info_size >= 28 && end <= data.len() {
            let block = &data[cursor..end];
            out.target_path = parse_link_info_local_path(block);
        }
        cursor = end;
    }

    // 3. 按 MS-SHLLINK 固定顺序解析 StringData
    if (flags & FLAG_HAS_NAME) != 0 {
        let (_, next) = read_string_data(data, cursor, is_unicode)?;
        cursor = next;
    }
    if (flags & FLAG_HAS_RELATIVE_PATH) != 0 {
        let (val, next) = read_string_data(data, cursor, is_unicode)?;
        if !val.trim().is_empty() {
            out.relative_path = Some(val);
        }
        cursor = next;
    }
    if (flags & FLAG_HAS_WORKING_DIR) != 0 {
        let (val, next) = read_string_data(data, cursor, is_unicode)?;
        if !val.trim().is_empty() {
            out.working_dir = Some(val);
        }
        cursor = next;
    }
    if (flags & FLAG_HAS_ARGUMENTS) != 0 {
        let (val, next) = read_string_data(data, cursor, is_unicode)?;
        if !val.trim().is_empty() {
            out.arguments = Some(val);
        }
        cursor = next;
    }
    if (flags & FLAG_HAS_ICON_LOCATION) != 0 {
        if let Some((val, next)) = read_string_data(data, cursor, is_unicode) {
            if !val.trim().is_empty() {
                out.icon_location = Some(val);
            }
            cursor = next;
        }
    }

    // 4. 解析可选的 ExtraData（如 EnvironmentVariableDataBlock 0xA0000001 中的 Unicode 目标路径）
    if let Some(env_target) = parse_extra_data_env_target(data, cursor) {
        let replace_current = match out.target_path.as_deref() {
            None => true,
            Some(cur) => cur.contains('\u{FFFD}') || cur.contains('?'),
        };
        if replace_current {
            out.target_path = Some(env_target);
        }
    }

    Some(out)
}

fn parse_link_info_local_path(block: &[u8]) -> Option<String> {
    let header_size = read_u32_le(block, 4)? as usize;
    let info_flags = read_u32_le(block, 8)?;
    if (info_flags & LINK_INFO_VOLUME_ID_AND_LOCAL_BASE_PATH) == 0 {
        return None;
    }

    // 若扩展头长度 >= 0x24，优先读取 Unicode 字段（支持中文路径）
    if header_size >= 0x24 && block.len() >= 0x24 {
        let base_u_off = read_u32_le(block, 28)? as usize;
        let suffix_u_off = read_u32_le(block, 32)? as usize;
        if base_u_off > 0 && base_u_off < block.len() {
            let base = read_utf16_cstr(&block[base_u_off..]);
            let suffix = if suffix_u_off > 0 && suffix_u_off < block.len() {
                read_utf16_cstr(&block[suffix_u_off..])
            } else {
                String::new()
            };
            let combined = combine_base_and_suffix(&base, &suffix);
            if !combined.is_empty() {
                return Some(combined);
            }
        }
    }

    // 回退 ANSI LocalBasePath + CommonPathSuffix
    let base_off = read_u32_le(block, 16)? as usize;
    let suffix_off = read_u32_le(block, 24)? as usize;
    if base_off > 0 && base_off < block.len() {
        let base = read_ansi_cstr(&block[base_off..]);
        let suffix = if suffix_off > 0 && suffix_off < block.len() {
            read_ansi_cstr(&block[suffix_off..])
        } else {
            String::new()
        };
        let combined = combine_base_and_suffix(&base, &suffix);
        if !combined.is_empty() {
            return Some(combined);
        }
    }
    None
}

fn combine_base_and_suffix(base: &str, suffix: &str) -> String {
    let b = base.trim();
    let s = suffix.trim();
    if s.is_empty() {
        b.to_string()
    } else if b.ends_with('\\') || b.ends_with('/') {
        format!("{b}{s}")
    } else {
        format!("{b}\\{s}")
    }
}

fn read_string_data(data: &[u8], offset: usize, is_unicode: bool) -> Option<(String, usize)> {
    let count = read_u16_le(data, offset)? as usize;
    let start = offset.checked_add(2)?;
    if is_unicode {
        let byte_len = count.checked_mul(2)?;
        let end = start.checked_add(byte_len)?;
        let slice = data.get(start..end)?;
        let utf16: Vec<u16> = slice
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Some((String::from_utf16_lossy(&utf16), end))
    } else {
        let end = start.checked_add(count)?;
        let slice = data.get(start..end)?;
        Some((decode_ansi_bytes(slice), end))
    }
}

fn parse_extra_data_env_target(data: &[u8], mut cursor: usize) -> Option<String> {
    while cursor + 4 <= data.len() {
        let block_size = read_u32_le(data, cursor)? as usize;
        if block_size < 4 {
            break;
        }
        let end = cursor.checked_add(block_size)?;
        if end > data.len() {
            break;
        }
        // EnvironmentVariableDataBlock: BlockSize >= 0x0314 (788), Signature = 0xA0000001
        if block_size >= 788 {
            if let Some(sig) = read_u32_le(data, cursor + 4) {
                if sig == 0xA000_0001 {
                    let unicode_target = read_utf16_cstr(&data[cursor + 268..cursor + 788]);
                    let trimmed_u = unicode_target.trim();
                    if !trimmed_u.is_empty() {
                        return Some(trimmed_u.to_string());
                    }
                    let ansi_target = read_ansi_cstr(&data[cursor + 8..cursor + 268]);
                    let trimmed_a = ansi_target.trim();
                    if !trimmed_a.is_empty() {
                        return Some(trimmed_a.to_string());
                    }
                }
            }
        }
        cursor = end;
    }
    None
}

fn read_ansi_cstr(slice: &[u8]) -> String {
    let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    decode_ansi_bytes(&slice[..len])
}

/// 按 Windows 系统 ANSI 代码页（简体中文环境为 GBK/CP936）解码 `.lnk` 中的 ANSI 字节串，
/// 彻底修复直接按 UTF-8 解码导致的中文目录乱码（如 `英雄联盟` -> `Ӣ`）
fn decode_ansi_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.is_ascii() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    #[cfg(windows)]
    {
        if let Some(decoded) =
            decode_windows_codepage(bytes, windows::Win32::Globalization::CP_ACP)
        {
            return decoded;
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(windows)]
fn decode_windows_codepage(bytes: &[u8], code_page: u32) -> Option<String> {
    use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};

    if bytes.is_empty() {
        return Some(String::new());
    }
    unsafe {
        let wide_len = MultiByteToWideChar(
            code_page,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            bytes,
            None,
        );
        if wide_len <= 0 {
            return None;
        }
        let mut wide = vec![0u16; wide_len as usize];
        let written = MultiByteToWideChar(
            code_page,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            bytes,
            Some(&mut wide),
        );
        if written <= 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&wide[..written as usize]))
    }
}

fn strip_verbatim_prefix(path: PathBuf) -> String {
    let raw = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{unc}");
        }
        if let Some(stripped) = raw.strip_prefix(r"\\?\") {
            return stripped.to_string();
        }
    }
    raw
}

fn expand_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after[end + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn read_utf16_cstr(slice: &[u8]) -> String {
    let mut units = Vec::new();
    for pair in slice.chunks_exact(2) {
        let ch = u16::from_le_bytes([pair[0], pair[1]]);
        if ch == 0 {
            break;
        }
        units.push(ch);
    }
    String::from_utf16_lossy(&units)
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let s = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let s = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_unicode_str_data(out: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().collect();
        out.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }

    #[test]
    fn parses_unicode_shell_link_target_and_args() {
        let mut buf = vec![0u8; HEADER_SIZE as usize];
        buf[0..4].copy_from_slice(&HEADER_SIZE.to_le_bytes());
        buf[4..20].copy_from_slice(&SHELL_LINK_CLSID);
        let flags = FLAG_HAS_LINK_INFO
            | FLAG_HAS_WORKING_DIR
            | FLAG_HAS_ARGUMENTS
            | FLAG_IS_UNICODE;
        buf[20..24].copy_from_slice(&flags.to_le_bytes());

        // 构造带 Unicode LocalBasePath 的 LinkInfo（header_size = 0x24 = 36）
        let target_path = r"C:\Program Files\工具箱\FileX.exe";
        let target_utf16: Vec<u8> = target_path
            .encode_utf16()
            .chain(Some(0))
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let suffix_utf16 = [0u8, 0u8];
        let base_u_off = 36u32;
        let suffix_u_off = base_u_off + target_utf16.len() as u32;
        let link_info_size = suffix_u_off + suffix_utf16.len() as u32;

        let mut link_info = vec![0u8; 36];
        link_info[0..4].copy_from_slice(&link_info_size.to_le_bytes());
        link_info[4..8].copy_from_slice(&36u32.to_le_bytes());
        link_info[8..12].copy_from_slice(&LINK_INFO_VOLUME_ID_AND_LOCAL_BASE_PATH.to_le_bytes());
        link_info[28..32].copy_from_slice(&base_u_off.to_le_bytes());
        link_info[32..36].copy_from_slice(&suffix_u_off.to_le_bytes());
        link_info.extend_from_slice(&target_utf16);
        link_info.extend_from_slice(&suffix_utf16);
        buf.extend_from_slice(&link_info);

        // StringData: WorkingDir + Arguments
        push_unicode_str_data(&mut buf, r"C:\Program Files\工具箱");
        push_unicode_str_data(&mut buf, "--minimized");

        let parsed = parse_lnk_bytes(&buf).unwrap();
        assert_eq!(parsed.target_path.as_deref(), Some(target_path));
        assert_eq!(
            parsed.working_dir.as_deref(),
            Some(r"C:\Program Files\工具箱")
        );
        assert_eq!(parsed.arguments.as_deref(), Some("--minimized"));
    }

    #[test]
    fn rejects_invalid_header() {
        assert_eq!(parse_lnk_bytes(b"not a valid lnk file"), None);
    }

    #[test]
    fn parses_environment_variable_data_block_unicode_target() {
        let mut buf = vec![0u8; HEADER_SIZE as usize];
        buf[0..4].copy_from_slice(&HEADER_SIZE.to_le_bytes());
        buf[4..20].copy_from_slice(&SHELL_LINK_CLSID);
        buf[20..24].copy_from_slice(&FLAG_IS_UNICODE.to_le_bytes());

        // EnvironmentVariableDataBlock (788 bytes, signature 0xA0000001)
        let mut block = vec![0u8; 788];
        block[0..4].copy_from_slice(&788u32.to_le_bytes());
        block[4..8].copy_from_slice(&0xA000_0001u32.to_le_bytes());
        let target = r"D:\WeGameApps\英雄联盟\WeGameLauncher\launcher.exe";
        for (idx, u) in target.encode_utf16().enumerate() {
            let off = 268 + idx * 2;
            block[off..off + 2].copy_from_slice(&u.to_le_bytes());
        }
        buf.extend_from_slice(&block);
        // Terminal block
        buf.extend_from_slice(&0u32.to_le_bytes());

        let parsed = parse_lnk_bytes(&buf).unwrap();
        assert_eq!(parsed.target_path.as_deref(), Some(target));
    }

    #[cfg(windows)]
    #[test]
    fn decodes_gbk_chinese_path_bytes_on_windows() {
        // "英雄联盟" 的 GBK (CP936) 编码字节：若误按 UTF-8 解码会产生 "Ӣ"
        let gbk_bytes: &[u8] = &[
            b'D', b':', b'\\', 0xD3, 0xA2, 0xD0, 0xDB, 0xC1, 0xAA, 0xC3, 0xCB, b'\\', b'a', b'.',
            b'e', b'x', b'e',
        ];
        let decoded = decode_windows_codepage(gbk_bytes, 936).unwrap();
        assert_eq!(decoded, r"D:\英雄联盟\a.exe");
    }
}
