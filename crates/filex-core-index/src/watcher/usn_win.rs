#![cfg(windows)]

//! Windows NTFS USN Journal 实时增量变更监听器（`FSCTL_READ_USN_JOURNAL`）
//!
//! 监听卷上的创建、删除、内容扩缩容、重命名事件，转化为 `FsChangeEvent` 后交给
//! `FileIndex::apply_change` 做 `O(depth)` 祖先文件夹大小同步。

use std::collections::HashMap;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use filex_protocol::EntryKind;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FileIdType, GetFinalPathNameByHandleW, OpenFileById, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, VOLUME_NAME_DOS,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0,
    USN_JOURNAL_DATA_V0, USN_REASON_CLOSE, USN_REASON_DATA_EXTEND, USN_REASON_DATA_OVERWRITE,
    USN_REASON_DATA_TRUNCATION, USN_REASON_FILE_CREATE, USN_REASON_FILE_DELETE,
    USN_REASON_RENAME_NEW_NAME, USN_REASON_RENAME_OLD_NAME, USN_RECORD_V2,
};

use crate::scanner::ntfs_win::to_wide_null;
use crate::tree::{FsChangeEvent, RawEntry};
use crate::IndexError;

const WATCH_REASON_MASK: u32 = USN_REASON_FILE_CREATE
    | USN_REASON_FILE_DELETE
    | USN_REASON_DATA_EXTEND
    | USN_REASON_DATA_TRUNCATION
    | USN_REASON_DATA_OVERWRITE
    | USN_REASON_RENAME_OLD_NAME
    | USN_REASON_RENAME_NEW_NAME
    | USN_REASON_CLOSE;

/// NTFS 根目录固定 MFT 记录号（低 48 位为 5，高 16 位为序列号）
const NTFS_ROOT_MFT_RECORD: u64 = 5;
const MFT_RECORD_NUMBER_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
const MAX_FRN_PATH_CACHE: usize = 65_536;

pub struct UsnJournalWatcher {
    drive: char,
    handle: HANDLE,
    /// 用于 `OpenFileById` 的卷内目录提示句柄（`X:\`），部分 Windows 版本不接受原始 `\\.\X:` 卷句柄
    hint_handle: HANDLE,
    journal_id: u64,
    next_usn: i64,
    /// 记录正在进行的重命名旧路径（FRN -> old_path）
    pending_renames: HashMap<u64, PathBuf>,
    /// 缓存已知目录 FRN 对应的真实完整路径（上限 `MAX_FRN_PATH_CACHE` 防止长驻内存膨胀）
    frn_paths: HashMap<u64, PathBuf>,
}

// Windows 卷句柄可在单线程或受互斥锁保护的后台线程间安全传递
unsafe impl Send for UsnJournalWatcher {}

impl Drop for UsnJournalWatcher {
    fn drop(&mut self) {
        if !self.hint_handle.is_invalid() && self.hint_handle != self.handle {
            unsafe {
                let _ = CloseHandle(self.hint_handle);
            }
        }
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

impl UsnJournalWatcher {
    pub fn open(drive: char) -> Result<Self, IndexError> {
        let device = format!("\\\\.\\{drive}:");
        let wide = to_wide_null(&device);

        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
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
        })?;

        let mut journal = USN_JOURNAL_DATA_V0::default();
        let mut returned = 0u32;
        if let Err(err) = unsafe {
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
        } {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(IndexError::Ntfs(format!(
                "USN 监听初始化 FSCTL_QUERY_USN_JOURNAL 失败: {err}"
            )));
        }

        // 打开卷根目录 `X:\` 作为 `OpenFileById` 的 `hVolumeHint`（仅元数据访问权限 0，零锁冲突）
        let root_dir = format!("{drive}:\\");
        let root_wide = to_wide_null(&root_dir);
        let hint_handle = unsafe {
            CreateFileW(
                PCWSTR(root_wide.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                HANDLE::default(),
            )
        }
        .unwrap_or(handle);

        Ok(Self {
            drive,
            handle,
            hint_handle,
            journal_id: journal.UsnJournalID,
            next_usn: journal.NextUsn,
            pending_renames: HashMap::new(),
            frn_paths: HashMap::new(),
        })
    }

    /// 根据父目录 NTFS FRN 反查真实完整路径（优先命中缓存，未命中时通过 `OpenFileById` + `GetFinalPathNameByHandleW` 懒解析）
    fn resolve_dir_path_by_frn(&mut self, frn: u64) -> Option<PathBuf> {
        if let Some(cached) = self.frn_paths.get(&frn) {
            return Some(cached.clone());
        }
        if (frn & MFT_RECORD_NUMBER_MASK) == NTFS_ROOT_MFT_RECORD {
            let root = PathBuf::from(format!("{}:\\", self.drive));
            self.cache_frn_path(frn, root.clone());
            return Some(root);
        }

        let desc = FILE_ID_DESCRIPTOR {
            dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
            Type: FileIdType,
            Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: frn as i64 },
        };

        let dir_handle = unsafe {
            OpenFileById(
                self.hint_handle,
                &desc,
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            )
        }
        .ok()?;

        let resolved = query_final_path(dir_handle);
        unsafe {
            let _ = CloseHandle(dir_handle);
        }

        let clean = resolved?;
        self.cache_frn_path(frn, clean.clone());
        Some(clean)
    }

    fn cache_frn_path(&mut self, frn: u64, path: PathBuf) {
        if self.frn_paths.len() >= MAX_FRN_PATH_CACHE {
            self.frn_paths.clear();
        }
        self.frn_paths.insert(frn, path);
    }

    /// 读取自上次 `next_usn` 以来的增量 USN 记录批次
    pub fn poll_once(&mut self) -> Result<Vec<FsChangeEvent>, IndexError> {
        let read_data = READ_USN_JOURNAL_DATA_V0 {
            StartUsn: self.next_usn,
            ReasonMask: WATCH_REASON_MASK,
            ReturnOnlyOnClose: 0,
            Timeout: 0,
            BytesToWaitFor: 0,
            UsnJournalID: self.journal_id,
        };

        let mut buffer = vec![0u8; 64 * 1024];
        let mut bytes_returned = 0u32;

        unsafe {
            DeviceIoControl(
                self.handle,
                FSCTL_READ_USN_JOURNAL,
                Some(&read_data as *const _ as *const _),
                size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                Some(buffer.as_mut_ptr() as *mut _),
                buffer.len() as u32,
                Some(&mut bytes_returned),
                None,
            )
        }
        .map_err(|err| IndexError::Ntfs(format!("FSCTL_READ_USN_JOURNAL 失败: {err}")))?;

        if bytes_returned <= 8 {
            return Ok(Vec::new());
        }

        let updated_usn = i64::from_le_bytes(buffer[0..8].try_into().unwrap());
        self.next_usn = updated_usn;

        let mut events = Vec::new();
        let mut offset = 8usize;
        let total = bytes_returned as usize;

        while offset + size_of::<USN_RECORD_V2>() <= total {
            let rec_ptr = unsafe { buffer.as_ptr().add(offset) as *const USN_RECORD_V2 };
            let rec = unsafe { &*rec_ptr };
            if rec.RecordLength == 0 || offset + rec.RecordLength as usize > total {
                break;
            }

            let name_off = offset + rec.FileNameOffset as usize;
            let name_len = rec.FileNameLength as usize;
            if name_off + name_len <= total {
                let utf16 = unsafe {
                    std::slice::from_raw_parts(
                        buffer.as_ptr().add(name_off) as *const u16,
                        name_len / 2,
                    )
                };
                let name = String::from_utf16_lossy(utf16);
                let kind = if (rec.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
                    EntryKind::Symlink
                } else if (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
                    EntryKind::Directory
                } else {
                    EntryKind::File
                };

                let Some(parent_path) =
                    self.resolve_dir_path_by_frn(rec.ParentFileReferenceNumber)
                else {
                    // 父目录已不存在（如瞬态临时目录已被删除），安全跳过，严禁误挂到盘符根目录制造幽灵条目
                    offset += rec.RecordLength as usize;
                    continue;
                };
                let full_path = parent_path.join(&name);

                let reason = rec.Reason;
                if (reason & USN_REASON_RENAME_OLD_NAME) != 0 {
                    self.pending_renames
                        .insert(rec.FileReferenceNumber, full_path.clone());
                } else if (reason & USN_REASON_RENAME_NEW_NAME) != 0 {
                    if let Some(old_path) = self.pending_renames.remove(&rec.FileReferenceNumber) {
                        if kind == EntryKind::Directory {
                            // 目录重命名可能改变其所有子目录路径，清空缓存由后续事件按需重建
                            self.frn_paths.clear();
                            self.cache_frn_path(rec.FileReferenceNumber, full_path.clone());
                        }
                        events.push(FsChangeEvent::Rename {
                            old_path,
                            new_path: full_path,
                        });
                    }
                } else if (reason & USN_REASON_FILE_DELETE) != 0 {
                    if kind == EntryKind::Directory {
                        self.frn_paths.clear();
                    } else {
                        self.frn_paths.remove(&rec.FileReferenceNumber);
                    }
                    events.push(FsChangeEvent::Remove { path: full_path });
                } else if (reason & USN_REASON_FILE_CREATE) != 0 {
                    let (own_size, modified_unix_ms) = match std::fs::metadata(&full_path) {
                        Ok(meta) => {
                            let sz = if kind == EntryKind::File {
                                meta.len()
                            } else {
                                0
                            };
                            let modified = meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_millis() as i64);
                            (sz, modified)
                        }
                        Err(_) => (0, None),
                    };
                    if kind == EntryKind::Directory {
                        self.cache_frn_path(rec.FileReferenceNumber, full_path.clone());
                    }
                    events.push(FsChangeEvent::Upsert(RawEntry {
                        parent_path: full_path.parent().map(Path::to_path_buf),
                        path: full_path,
                        name,
                        kind,
                        own_size,
                        modified_unix_ms,
                    }));
                } else if (reason
                    & (USN_REASON_DATA_EXTEND
                        | USN_REASON_DATA_TRUNCATION
                        | USN_REASON_DATA_OVERWRITE
                        | USN_REASON_CLOSE))
                    != 0
                    && kind == EntryKind::File
                {
                    if let Ok(meta) = std::fs::metadata(&full_path) {
                        events.push(FsChangeEvent::UpdateSize {
                            path: full_path,
                            new_size: meta.len(),
                        });
                    }
                }
            }

            offset += rec.RecordLength as usize;
        }

        Ok(events)
    }
}

fn query_final_path(handle: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 512];
    let mut len = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, VOLUME_NAME_DOS) } as usize;
    if len == 0 {
        return None;
    }
    if len >= buf.len() {
        buf.resize(len + 1, 0);
        len = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, VOLUME_NAME_DOS) } as usize;
        if len == 0 || len >= buf.len() {
            return None;
        }
    }
    let raw = String::from_utf16_lossy(&buf[..len]);
    Some(crate::scanner::strip_windows_verbatim_prefix(PathBuf::from(raw)))
}
