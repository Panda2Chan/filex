#![cfg(windows)]

//! Windows NTFS 底层 `$MFT` 零 syscall 直读 + USN 兜底扫描器
//!
//! M2 升级：
//! 1. **主路径（WizTree 原理）**：打开卷设备 `\\.\X:` -> 读取引导扇区 BPB ->
//!    读取 `$MFT` 记录 0 获取其 Data Runs -> 按 4MB 对齐缓冲区连续顺序扫描全部 `$MFT` 记录，
//!    直接从 `$DATA (0x80)` 提取全盘文件精确字节大小与修改时间，全程零 `std::fs::metadata` 系统调用！
//! 2. **兜底路径**：若卷结构特殊导致 `$MFT` 直读失败，自动回退 `FSCTL_ENUM_USN_DATA` 枚举。

use std::collections::HashMap;
use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use filex_protocol::EntryKind;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_HANDLE_EOF, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetVolumeInformationW, ReadFile, SetFilePointerEx, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_BEGIN, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_ENUM_USN_DATA, FSCTL_QUERY_USN_JOURNAL, MFT_ENUM_DATA_V0, USN_JOURNAL_DATA_V0,
    USN_RECORD_V2,
};

use crate::ntfs_parser::{
    parse_boot_sector, parse_mft_record, MFT_ROOT_RECORD_NUMBER, ParsedMftRecord,
};
use crate::scanner::VolumeScanner;
use crate::tree::{FileIndex, RawEntry};
use crate::IndexError;

/// 判断路径是否为形如 `C:\` 的 NTFS 盘符根目录
pub fn is_ntfs_volume_root(path: &Path) -> bool {
    let Some(drive) = extract_drive_letter(path) else {
        return false;
    };
    let root_wide = to_wide_null(&format!("{drive}:\\"));
    let mut fs_name = [0u16; 32];
    let ok = unsafe {
        GetVolumeInformationW(
            PCWSTR(root_wide.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut fs_name),
        )
    };
    if ok.is_err() {
        return false;
    }
    let len = fs_name.iter().position(|&c| c == 0).unwrap_or(fs_name.len());
    String::from_utf16_lossy(&fs_name[..len]).eq_ignore_ascii_case("NTFS")
}

#[derive(Debug, Default)]
pub struct NtfsMftScanner;

impl VolumeScanner for NtfsMftScanner {
    fn backend_name(&self) -> &'static str {
        "ntfs-mft-direct"
    }

    fn scan_roots(&self, roots: &[PathBuf]) -> Result<FileIndex, IndexError> {
        let start = Instant::now();
        let mut all_entries = Vec::new();
        let mut scanned_roots = Vec::new();
        let mut used_direct = true;

        for root in roots {
            let Some(drive) = extract_drive_letter(root) else {
                return Err(IndexError::Ntfs(format!(
                    "路径 {} 不是有效盘符根目录",
                    root.display()
                )));
            };
            match scan_ntfs_drive_direct_mft(drive) {
                Ok(volume_entries) => {
                    scanned_roots.push(PathBuf::from(format!("{drive}:\\")));
                    all_entries.extend(volume_entries);
                }
                Err(err) => {
                    tracing::warn!(
                        "卷 {}:\\ 直接读取 $MFT 失败（{}），回退至 FSCTL_ENUM_USN_DATA",
                        drive,
                        err
                    );
                    used_direct = false;
                    let fallback_entries = scan_ntfs_drive_usn_enum(drive)?;
                    scanned_roots.push(PathBuf::from(format!("{drive}:\\")));
                    all_entries.extend(fallback_entries);
                }
            }
        }

        let elapsed_ms = start.elapsed().as_millis() as u64;
        let backend = if used_direct {
            "ntfs-mft-direct"
        } else {
            "ntfs-usn-enum"
        };
        Ok(FileIndex::build_from_entries(
            scanned_roots,
            all_entries,
            backend,
            elapsed_ms,
        ))
    }
}

fn open_volume_handle(drive: char) -> Result<HANDLE, IndexError> {
    let volume_device = format!("\\\\.\\{drive}:");
    let wide_device = to_wide_null(&volume_device);

    unsafe {
        CreateFileW(
            PCWSTR(wide_device.as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
    }
    .map_err(|err| IndexError::PermissionDenied {
        path: PathBuf::from(format!("{drive}:\\")),
        reason: err.to_string(),
    })
}

fn read_volume_exact(handle: HANDLE, offset: u64, buf: &mut [u8]) -> Result<usize, IndexError> {
    unsafe {
        SetFilePointerEx(handle, offset as i64, None, FILE_BEGIN)
            .map_err(|e| IndexError::Ntfs(format!("定位卷偏移 {offset} 失败: {e}")))?;
        let mut read_bytes = 0u32;
        ReadFile(handle, Some(buf), Some(&mut read_bytes), None)
            .map_err(|e| IndexError::Ntfs(format!("读取卷数据失败: {e}")))?;
        Ok(read_bytes as usize)
    }
}

/// 主路径：顺序读取 `$MFT` Data Runs，零 syscall 一次性提取全盘文件名、父子关系与精确体积
fn scan_ntfs_drive_direct_mft(drive: char) -> Result<Vec<RawEntry>, IndexError> {
    let handle = open_volume_handle(drive)?;
    let res = read_mft_direct(drive, handle);
    unsafe {
        let _ = CloseHandle(handle);
    }
    res
}

fn read_mft_direct(drive: char, handle: HANDLE) -> Result<Vec<RawEntry>, IndexError> {
    // 1. 读取 512 字节引导扇区（按 4096 对齐读取以兼容 4Kn 磁盘）
    let mut boot_buf = [0u8; 4096];
    let n = read_volume_exact(handle, 0, &mut boot_buf)?;
    if n < 512 {
        return Err(IndexError::Ntfs("引导扇区读取长度不足 512 字节".into()));
    }
    let bpb = parse_boot_sector(&boot_buf[..512])
        .map_err(|e| IndexError::Ntfs(format!("解析 NTFS BPB 失败: {e:?}")))?;

    // 2. 读取 $MFT 记录 0（按扇区/簇对齐读取）并提取 $MFT 自身的 Data Runs
    let read_rec0_len = bpb.mft_record_size.max(bpb.bytes_per_sector as usize);
    let mut rec0_buf = vec![0u8; read_rec0_len];
    let n0 = read_volume_exact(handle, bpb.mft_start_offset(), &mut rec0_buf)?;
    if n0 < bpb.mft_record_size {
        return Err(IndexError::Ntfs("读取 $MFT 记录 0 长度不足".into()));
    }
    let mft_self = parse_mft_record(&rec0_buf[..bpb.mft_record_size], 0, true)
        .map_err(|e| IndexError::Ntfs(format!("解析 $MFT 记录 0 失败: {e:?}")))?
        .ok_or_else(|| IndexError::Ntfs("$MFT 记录 0 无效".into()))?;

    if mft_self.data_runs.is_empty() {
        return Err(IndexError::Ntfs("$MFT 记录 0 未包含 Data Runs".into()));
    }

    // 3. 按 4MB 对齐块顺序遍历全部 Data Runs，连续扫描所有 MFT 记录
    let chunk_clusters = ((4 * 1024 * 1024) / bpb.bytes_per_cluster).max(1);
    let chunk_bytes = (chunk_clusters * bpb.bytes_per_cluster) as usize;
    let mut chunk_buf = vec![0u8; chunk_bytes];

    let estimated_records = (mft_self.file_size / bpb.mft_record_size as u64) as usize;
    let mut records: HashMap<u64, ParsedMftRecord> =
        HashMap::with_capacity(estimated_records.min(2_000_000));

    let mut current_rec_index = 0u64;
    let mut leftover: Vec<u8> = Vec::with_capacity(bpb.mft_record_size);

    for run in &mft_self.data_runs {
        let run_total_bytes = run.cluster_count.saturating_mul(bpb.bytes_per_cluster);
        let Some(start_lcn) = run.lcn else {
            // 稀疏区直接跳过对应记录序号
            current_rec_index += run_total_bytes / bpb.mft_record_size as u64;
            continue;
        };

        let mut remaining_clusters = run.cluster_count;
        let mut cursor_lcn = start_lcn;

        while remaining_clusters > 0 {
            let take_clusters = remaining_clusters.min(chunk_clusters);
            let bytes_to_read = (take_clusters * bpb.bytes_per_cluster) as usize;
            let disk_offset = cursor_lcn.saturating_mul(bpb.bytes_per_cluster);
            let actual = read_volume_exact(handle, disk_offset, &mut chunk_buf[..bytes_to_read])?;
            if actual == 0 {
                break;
            }

            // 处理跨块边界的残余记录，保持严格对齐
            let mut slice_offset = 0usize;
            if !leftover.is_empty() {
                let need = bpb.mft_record_size - leftover.len();
                if actual >= need {
                    leftover.extend_from_slice(&chunk_buf[..need]);
                    if let Ok(Some(parsed)) =
                        parse_mft_record(&leftover, current_rec_index, false)
                    {
                        if parsed.record_number >= 16 {
                            records.insert(parsed.record_number, parsed);
                        }
                    }
                    leftover.clear();
                    current_rec_index += 1;
                    slice_offset = need;
                } else {
                    leftover.extend_from_slice(&chunk_buf[..actual]);
                    remaining_clusters -= take_clusters;
                    cursor_lcn += take_clusters;
                    continue;
                }
            }

            while slice_offset + bpb.mft_record_size <= actual {
                let rec_slice = &chunk_buf[slice_offset..slice_offset + bpb.mft_record_size];
                if let Ok(Some(parsed)) = parse_mft_record(rec_slice, current_rec_index, false) {
                    // 跳过 NTFS 系统元数据保留记录（0..15，例如 $MFT / $Bitmap / $LogFile）
                    if parsed.record_number >= 16 {
                        records.insert(parsed.record_number, parsed);
                    }
                }
                current_rec_index += 1;
                slice_offset += bpb.mft_record_size;
            }

            if slice_offset < actual {
                leftover.extend_from_slice(&chunk_buf[slice_offset..actual]);
            }

            remaining_clusters -= take_clusters;
            cursor_lcn += take_clusters;
        }
    }

    // 4. 基于 record_number -> parent_record_number 重建完整路径与 RawEntry
    let drive_root = PathBuf::from(format!("{drive}:\\"));
    let mut entries = Vec::with_capacity(records.len() + 1);
    entries.push(RawEntry {
        path: drive_root.clone(),
        parent_path: None,
        name: format!("{drive}:\\"),
        kind: EntryKind::Directory,
        own_size: 0,
        modified_unix_ms: None,
    });

    let mut path_cache: HashMap<u64, PathBuf> = HashMap::with_capacity(records.len() + 1);
    path_cache.insert(MFT_ROOT_RECORD_NUMBER, drive_root.clone());

    for (&rec_num, rec) in &records {
        let full_path = resolve_mft_path(rec_num, &drive_root, &records, &mut path_cache);
        let parent_path = full_path.parent().map(Path::to_path_buf);
        entries.push(RawEntry {
            path: full_path,
            parent_path,
            name: rec.name.clone(),
            kind: rec.kind,
            own_size: rec.file_size,
            modified_unix_ms: rec.modified_unix_ms,
        });
    }

    Ok(entries)
}

fn resolve_mft_path(
    rec_num: u64,
    drive_root: &Path,
    records: &HashMap<u64, ParsedMftRecord>,
    cache: &mut HashMap<u64, PathBuf>,
) -> PathBuf {
    if let Some(cached) = cache.get(&rec_num) {
        return cached.clone();
    }

    let mut chain = Vec::new();
    let mut current = rec_num;
    let mut guard = 0usize;
    while let Some(rec) = records.get(&current) {
        chain.push((current, rec.name.as_str()));
        let parent = rec.parent_record_number;
        if parent == current || parent == MFT_ROOT_RECORD_NUMBER || guard > 256 {
            break;
        }
        current = parent;
        guard += 1;
        if let Some(cached_parent) = cache.get(&current) {
            let mut path = cached_parent.clone();
            for (id, seg) in chain.into_iter().rev() {
                path.push(seg);
                cache.insert(id, path.clone());
            }
            return path;
        }
    }

    let mut path = drive_root.to_path_buf();
    for (id, seg) in chain.into_iter().rev() {
        path.push(seg);
        cache.insert(id, path.clone());
    }
    path
}

struct FrnRecord {
    parent_frn: u64,
    name: String,
    kind: EntryKind,
}

/// 兜底路径：通过 `FSCTL_ENUM_USN_DATA` 枚举 MFT 记录
fn scan_ntfs_drive_usn_enum(drive: char) -> Result<Vec<RawEntry>, IndexError> {
    let handle = open_volume_handle(drive)?;
    let result = enumerate_usn_records(drive, handle);
    unsafe {
        let _ = CloseHandle(handle);
    }
    result
}

fn enumerate_usn_records(drive: char, handle: HANDLE) -> Result<Vec<RawEntry>, IndexError> {
    let mut journal = USN_JOURNAL_DATA_V0::default();
    let mut returned = 0u32;

    unsafe {
        DeviceIoControl(
            handle,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some(&mut journal as *mut _ as *mut _),
            size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut returned),
            None,
        )
    }
    .map_err(|err| IndexError::Ntfs(format!("FSCTL_QUERY_USN_JOURNAL 失败: {err}")))?;

    let mut enum_data = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: 0,
        LowUsn: 0,
        HighUsn: journal.NextUsn,
    };

    let mut buffer = vec![0u8; 64 * 1024];
    let mut records: HashMap<u64, FrnRecord> = HashMap::with_capacity(131_072);

    loop {
        let mut bytes_returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_ENUM_USN_DATA,
                Some(&enum_data as *const _ as *const _),
                size_of::<MFT_ENUM_DATA_V0>() as u32,
                Some(buffer.as_mut_ptr() as *mut _),
                buffer.len() as u32,
                Some(&mut bytes_returned),
                None,
            )
        };

        if let Err(err) = ok {
            let last = unsafe { GetLastError() };
            if last == ERROR_HANDLE_EOF {
                break;
            }
            return Err(IndexError::Ntfs(format!(
                "FSCTL_ENUM_USN_DATA 失败: {err}"
            )));
        }

        if bytes_returned <= 8 {
            break;
        }

        let next_frn = u64::from_le_bytes(buffer[0..8].try_into().unwrap());
        enum_data.StartFileReferenceNumber = next_frn;

        let mut offset = 8usize;
        let total = bytes_returned as usize;
        while offset + size_of::<USN_RECORD_V2>() <= total {
            let rec_ptr = unsafe { buffer.as_ptr().add(offset) as *const USN_RECORD_V2 };
            let rec = unsafe { &*rec_ptr };
            if rec.RecordLength == 0 || offset + rec.RecordLength as usize > total {
                break;
            }

            let name_offset = offset + rec.FileNameOffset as usize;
            let name_bytes = rec.FileNameLength as usize;
            if name_offset + name_bytes <= total {
                let u16_slice = unsafe {
                    std::slice::from_raw_parts(
                        buffer.as_ptr().add(name_offset) as *const u16,
                        name_bytes / 2,
                    )
                };
                let name = String::from_utf16_lossy(u16_slice);
                let attrs = rec.FileAttributes;
                let kind = if (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
                    EntryKind::Symlink
                } else if (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
                    EntryKind::Directory
                } else {
                    EntryKind::File
                };

                records.insert(
                    rec.FileReferenceNumber,
                    FrnRecord {
                        parent_frn: rec.ParentFileReferenceNumber,
                        name,
                        kind,
                    },
                );
            }

            offset += rec.RecordLength as usize;
        }
    }

    let drive_root = PathBuf::from(format!("{drive}:\\"));
    let mut entries = Vec::with_capacity(records.len() + 1);
    entries.push(RawEntry {
        path: drive_root.clone(),
        parent_path: None,
        name: format!("{drive}:\\"),
        kind: EntryKind::Directory,
        own_size: 0,
        modified_unix_ms: None,
    });

    let mut path_cache: HashMap<u64, PathBuf> = HashMap::with_capacity(records.len());
    for (&frn, rec) in &records {
        let full_path = resolve_frn_path(frn, &drive_root, &records, &mut path_cache);
        let parent_path = full_path.parent().map(Path::to_path_buf);
        let own_size = if rec.kind == EntryKind::File {
            std::fs::metadata(&full_path).map(|m| m.len()).unwrap_or(0)
        } else {
            0
        };
        entries.push(RawEntry {
            path: full_path,
            parent_path,
            name: rec.name.clone(),
            kind: rec.kind,
            own_size,
            modified_unix_ms: None,
        });
    }

    Ok(entries)
}

fn resolve_frn_path(
    frn: u64,
    drive_root: &Path,
    records: &HashMap<u64, FrnRecord>,
    cache: &mut HashMap<u64, PathBuf>,
) -> PathBuf {
    if let Some(cached) = cache.get(&frn) {
        return cached.clone();
    }

    let mut chain = Vec::new();
    let mut current = frn;
    let mut guard = 0usize;
    while let Some(rec) = records.get(&current) {
        chain.push((current, rec.name.as_str()));
        if rec.parent_frn == current || guard > 256 {
            break;
        }
        current = rec.parent_frn;
        guard += 1;
        if let Some(cached_parent) = cache.get(&current) {
            let mut path = cached_parent.clone();
            for (id, seg) in chain.into_iter().rev() {
                path.push(seg);
                cache.insert(id, path.clone());
            }
            return path;
        }
    }

    let mut path = drive_root.to_path_buf();
    for (id, seg) in chain.into_iter().rev() {
        path.push(seg);
        cache.insert(id, path.clone());
    }
    path
}

pub(crate) fn extract_drive_letter(path: &Path) -> Option<char> {
    let raw = path.to_string_lossy();
    let s = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let rest = &s[2..];
        if rest.is_empty() || rest == "\\" || rest == "/" {
            return Some((bytes[0] as char).to_ascii_uppercase());
        }
    }
    None
}

pub(crate) fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}
