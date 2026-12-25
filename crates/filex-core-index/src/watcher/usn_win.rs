#![cfg(windows)]

//! Windows NTFS USN Journal 实时增量变更监听器（`FSCTL_READ_USN_JOURNAL`）
//!
//! 监听卷上的创建、删除、内容扩缩容、重命名事件，转化为 `FsChangeEvent` 后交给
//! `FileIndex::apply_change` 做 `O(depth)` 祖先文件夹大小同步。

use std::collections::HashMap;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use filex_protocol::EntryKind;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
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

pub struct UsnJournalWatcher {
    drive: char,
    handle: HANDLE,
    journal_id: u64,
    next_usn: i64,
    /// 记录正在进行的重命名旧路径（FRN -> old_path）
    pending_renames: HashMap<u64, PathBuf>,
    /// 缓存已知 FRN 路径用于快速拼装
    frn_paths: HashMap<u64, PathBuf>,
}

// Windows 卷句柄可在单线程或受互斥锁保护的后台线程间安全传递
unsafe impl Send for UsnJournalWatcher {}

impl Drop for UsnJournalWatcher {
    fn drop(&mut self) {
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

        Ok(Self {
            drive,
            handle,
            journal_id: journal.UsnJournalID,
            next_usn: journal.NextUsn,
            pending_renames: HashMap::new(),
            frn_paths: HashMap::new(),
        })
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

                let parent_path = self
                    .frn_paths
                    .get(&rec.ParentFileReferenceNumber)
                    .cloned()
                    .unwrap_or_else(|| PathBuf::from(format!("{}:\\", self.drive)));
                let full_path = parent_path.join(&name);

                let reason = rec.Reason;
                if (reason & USN_REASON_RENAME_OLD_NAME) != 0 {
                    self.pending_renames
                        .insert(rec.FileReferenceNumber, full_path.clone());
                } else if (reason & USN_REASON_RENAME_NEW_NAME) != 0 {
                    if let Some(old_path) = self.pending_renames.remove(&rec.FileReferenceNumber) {
                        self.frn_paths
                            .insert(rec.FileReferenceNumber, full_path.clone());
                        events.push(FsChangeEvent::Rename {
                            old_path,
                            new_path: full_path,
                        });
                    }
                } else if (reason & USN_REASON_FILE_DELETE) != 0 {
                    self.frn_paths.remove(&rec.FileReferenceNumber);
                    events.push(FsChangeEvent::Remove { path: full_path });
                } else if (reason & USN_REASON_FILE_CREATE) != 0 {
                    let own_size = if kind == EntryKind::File {
                        std::fs::metadata(&full_path).map(|m| m.len()).unwrap_or(0)
                    } else {
                        0
                    };
                    self.frn_paths
                        .insert(rec.FileReferenceNumber, full_path.clone());
                    events.push(FsChangeEvent::Upsert(RawEntry {
                        parent_path: full_path.parent().map(Path::to_path_buf),
                        path: full_path,
                        name,
                        kind,
                        own_size,
                        modified_unix_ms: None,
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
