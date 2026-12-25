//! 跨平台纯 Rust NTFS 二进制结构解析器
//!
//! 职责：
//! - 解析 NTFS 引导扇区（BPB）以定位 `$MFT` 起始簇和记录字节大小
//! - 执行 MFT 记录的 USA（Update Sequence Array）扇区尾修复与一致性校验
//! - 解析 `$STANDARD_INFORMATION (0x10)`、`$FILE_NAME (0x30)` 与 `$DATA (0x80)` 属性
//! - 解码非驻留属性的变长有符号 Data Runs，使 Windows 端能够顺序批量读取 `$MFT` 全量文件大小而无需逐文件 syscall
//!
//! 本模块不依赖 Win32 API，可在 macOS / Linux / Windows 全平台运行单元测试。

use filex_protocol::EntryKind;

pub const MFT_ROOT_RECORD_NUMBER: u64 = 5;
const FILE_MAGIC: &[u8; 4] = b"FILE";
const NTFS_OEM_ID: &[u8; 8] = b"NTFS    ";
const SECTOR_SIZE_FOR_USA: usize = 512;

const ATTR_STANDARD_INFO: u32 = 0x10;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_END_MARKER: u32 = 0xFFFF_FFFF;

const MFT_FLAG_IN_USE: u16 = 0x0001;
const MFT_FLAG_IS_DIRECTORY: u16 = 0x0002;
const FILE_ATTR_REPARSE_POINT: u32 = 0x0400;

/// Windows FILETIME (1601-01-01) 与 Unix Epoch (1970-01-01) 之间的 100ns 差值
const FILETIME_EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;

/// NTFS 引导扇区关键布局参数
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NtfsBootSector {
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u8,
    pub bytes_per_cluster: u64,
    pub mft_lcn: u64,
    pub mft_record_size: usize,
}

impl NtfsBootSector {
    /// `$MFT` 记录 0 在卷内的绝对字节偏移
    #[inline]
    pub fn mft_start_offset(&self) -> u64 {
        self.mft_lcn.saturating_mul(self.bytes_per_cluster)
    }
}

/// 非驻留属性中的单个物理簇区间
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataRun {
    /// 逻辑簇号（None 表示稀疏空洞区）
    pub lcn: Option<u64>,
    /// 该连续区间占用的簇数量
    pub cluster_count: u64,
}

/// 单条 MFT 记录解析结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMftRecord {
    pub record_number: u64,
    pub parent_record_number: u64,
    pub name: String,
    pub kind: EntryKind,
    /// 文件精确字节大小（来自默认未命名 `$DATA` 流，目录为 0）
    pub file_size: u64,
    pub allocated_size: u64,
    pub modified_unix_ms: Option<i64>,
    /// 若 `$DATA` 为非驻留，保留其 Data Runs（用于解析 `$MFT` 记录 0 自身的磁盘碎片分布）
    pub data_runs: Vec<DataRun>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NtfsParseError {
    BufferTooShort,
    InvalidOemId,
    InvalidLayout(&'static str),
    InvalidMagic,
    UsaMismatch { sector_index: usize },
    InvalidDataRun,
}

/// 解析 512 字节 NTFS 引导扇区（BPB）
pub fn parse_boot_sector(sector: &[u8]) -> Result<NtfsBootSector, NtfsParseError> {
    if sector.len() < 84 {
        return Err(NtfsParseError::BufferTooShort);
    }
    if &sector[0x03..0x0B] != NTFS_OEM_ID {
        return Err(NtfsParseError::InvalidOemId);
    }

    let bytes_per_sector = read_u16_le(sector, 0x0B)?;
    let sectors_per_cluster = sector[0x0D];
    if bytes_per_sector == 0 || !bytes_per_sector.is_power_of_two() || sectors_per_cluster == 0 {
        return Err(NtfsParseError::InvalidLayout("非法扇区或簇大小"));
    }

    let bytes_per_cluster = bytes_per_sector as u64 * sectors_per_cluster as u64;
    let mft_lcn = read_u64_le(sector, 0x30)?;
    let raw_clusters_per_record = sector[0x40] as i8;

    let mft_record_size = if raw_clusters_per_record > 0 {
        (raw_clusters_per_record as usize).saturating_mul(bytes_per_cluster as usize)
    } else if raw_clusters_per_record < 0 {
        let shift = (-raw_clusters_per_record) as u32;
        if shift >= 24 {
            return Err(NtfsParseError::InvalidLayout("MFT 记录大小位移越界"));
        }
        1usize << shift
    } else {
        return Err(NtfsParseError::InvalidLayout("MFT 记录大小为 0"));
    };

    if mft_record_size < 512 || mft_record_size % 512 != 0 {
        return Err(NtfsParseError::InvalidLayout("MFT 记录大小未按 512 字节对齐"));
    }

    Ok(NtfsBootSector {
        bytes_per_sector,
        sectors_per_cluster,
        bytes_per_cluster,
        mft_lcn,
        mft_record_size,
    })
}

/// 对单条 MFT 记录原地执行 USA（Update Sequence Array）扇区尾恢复
pub fn apply_usa_fixup(record: &mut [u8]) -> Result<(), NtfsParseError> {
    if record.len() < 48 {
        return Err(NtfsParseError::BufferTooShort);
    }
    if &record[0..4] != FILE_MAGIC {
        return Err(NtfsParseError::InvalidMagic);
    }

    let usa_offset = read_u16_le(record, 0x04)? as usize;
    let usa_count = read_u16_le(record, 0x06)? as usize;
    if usa_count == 0 {
        return Ok(());
    }
    let usa_end = usa_offset.saturating_add(usa_count.saturating_mul(2));
    if usa_end > record.len() {
        return Err(NtfsParseError::BufferTooShort);
    }

    let expected_usn = [record[usa_offset], record[usa_offset + 1]];
    for i in 1..usa_count {
        let sector_tail = i * SECTOR_SIZE_FOR_USA - 2;
        if sector_tail + 2 > record.len() {
            break;
        }
        if record[sector_tail] != expected_usn[0] || record[sector_tail + 1] != expected_usn[1] {
            return Err(NtfsParseError::UsaMismatch { sector_index: i });
        }
        let replacement_offset = usa_offset + i * 2;
        record[sector_tail] = record[replacement_offset];
        record[sector_tail + 1] = record[replacement_offset + 1];
    }

    Ok(())
}

/// 解析单条原始 MFT 记录（内部复制副本执行 Fixup，不修改调用方只读切片）
///
/// 返回 `Ok(None)` 表示该槽位未使用、已删除、或不含有效文件名（可安全跳过）。
pub fn parse_mft_record(
    raw_record: &[u8],
    fallback_record_number: u64,
    include_data_runs: bool,
) -> Result<Option<ParsedMftRecord>, NtfsParseError> {
    if raw_record.len() < 48 {
        return Err(NtfsParseError::BufferTooShort);
    }
    if &raw_record[0..4] != FILE_MAGIC {
        return Ok(None);
    }

    let flags = read_u16_le(raw_record, 0x16)?;
    if (flags & MFT_FLAG_IN_USE) == 0 {
        return Ok(None);
    }

    // 拷贝一份执行 USA 修复（典型大小 1024 字节，开销极低）
    let mut record = raw_record.to_vec();
    apply_usa_fixup(&mut record)?;

    let first_attr_offset = read_u16_le(&record, 0x14)? as usize;
    let is_directory = (flags & MFT_FLAG_IS_DIRECTORY) != 0;

    // NTFS 3.1+ 在偏移 0x2C 处保存 32 位 record number（超过 u32 时使用外部序号）
    let header_rec_num = read_u32_le(&record, 0x2C).unwrap_or(0) as u64;
    let record_number = if fallback_record_number > u32::MAX as u64 || header_rec_num == 0 {
        fallback_record_number
    } else {
        header_rec_num
    };

    let mut std_modified_ms: Option<i64> = None;
    let mut best_name: Option<(u8, u64, String, u64, u32, Option<i64>)> = None;
    let mut default_data_size: Option<u64> = None;
    let mut default_alloc_size: u64 = 0;
    let mut data_runs: Vec<DataRun> = Vec::new();

    let mut offset = first_attr_offset;
    while offset + 8 <= record.len() {
        let attr_type = read_u32_le(&record, offset)?;
        if attr_type == ATTR_END_MARKER {
            break;
        }
        let attr_len = read_u32_le(&record, offset + 4)? as usize;
        if attr_len < 16 || offset + attr_len > record.len() {
            break;
        }

        let attr_slice = &record[offset..offset + attr_len];
        let non_resident = attr_slice[8] != 0;
        let name_len = attr_slice[9];

        match attr_type {
            ATTR_STANDARD_INFO if !non_resident => {
                if let Some(val) = resident_value(attr_slice) {
                    if val.len() >= 16 {
                        if let Ok(ft) = read_u64_le(val, 0x08) {
                            std_modified_ms = filetime_to_unix_ms(ft);
                        }
                    }
                }
            }
            ATTR_FILE_NAME if !non_resident => {
                if let Some(val) = resident_value(attr_slice) {
                    if let Some(parsed_fn) = parse_file_name_attr(val) {
                        // 优先采用非 DOS 8.3 短名（Win32=1 / Win32+DOS=3 / POSIX=0）
                        let should_replace = match &best_name {
                            None => true,
                            Some((prev_ns, _, _, _, _, _)) => {
                                namespace_priority(parsed_fn.0) > namespace_priority(*prev_ns)
                            }
                        };
                        if should_replace {
                            best_name = Some(parsed_fn);
                        }
                    }
                }
            }
            ATTR_DATA if name_len == 0 => {
                if !non_resident {
                    if let Ok(vlen) = read_u32_le(attr_slice, 0x10) {
                        default_data_size = Some(vlen as u64);
                        default_alloc_size = vlen as u64;
                    }
                } else if attr_slice.len() >= 0x38 {
                    let alloc = read_u64_le(attr_slice, 0x28).unwrap_or(0);
                    let real = read_u64_le(attr_slice, 0x30).unwrap_or(0);
                    default_data_size = Some(real);
                    default_alloc_size = alloc;

                    if include_data_runs {
                        if let Ok(runs_off) = read_u16_le(attr_slice, 0x20) {
                            let runs_off = runs_off as usize;
                            if runs_off < attr_slice.len() {
                                if let Ok(runs) = decode_data_runs(&attr_slice[runs_off..]) {
                                    data_runs = runs;
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        offset += attr_len;
    }

    let Some((_, parent_record_number, name, fn_real_size, fn_flags, fn_modified_ms)) = best_name
    else {
        return Ok(None);
    };

    let kind = if (fn_flags & FILE_ATTR_REPARSE_POINT) != 0 {
        EntryKind::Symlink
    } else if is_directory {
        EntryKind::Directory
    } else {
        EntryKind::File
    };

    let file_size = if kind == EntryKind::Directory {
        0
    } else {
        default_data_size.unwrap_or(fn_real_size)
    };

    Ok(Some(ParsedMftRecord {
        record_number,
        parent_record_number,
        name,
        kind,
        file_size,
        allocated_size: if kind == EntryKind::Directory {
            0
        } else {
            default_alloc_size
        },
        modified_unix_ms: std_modified_ms.or(fn_modified_ms),
        data_runs,
    }))
}

/// 解码 NTFS 非驻留属性的变长有符号 Data Runs
pub fn decode_data_runs(bytes: &[u8]) -> Result<Vec<DataRun>, NtfsParseError> {
    let mut runs = Vec::new();
    let mut pos = 0usize;
    let mut current_lcn: i64 = 0;

    while pos < bytes.len() {
        let header = bytes[pos];
        pos += 1;
        if header == 0 {
            break;
        }

        let len_size = (header & 0x0F) as usize;
        let off_size = ((header >> 4) & 0x0F) as usize;
        if len_size == 0 || len_size > 8 || off_size > 8 {
            return Err(NtfsParseError::InvalidDataRun);
        }
        if pos + len_size + off_size > bytes.len() {
            return Err(NtfsParseError::InvalidDataRun);
        }

        let mut cluster_count = 0u64;
        for i in 0..len_size {
            cluster_count |= (bytes[pos + i] as u64) << (i * 8);
        }
        pos += len_size;

        let lcn = if off_size == 0 {
            None
        } else {
            let delta = read_signed_le(&bytes[pos..pos + off_size]);
            pos += off_size;
            current_lcn = current_lcn
                .checked_add(delta)
                .ok_or(NtfsParseError::InvalidDataRun)?;
            if current_lcn < 0 {
                return Err(NtfsParseError::InvalidDataRun);
            }
            Some(current_lcn as u64)
        };

        runs.push(DataRun { lcn, cluster_count });
    }

    Ok(runs)
}

/// 将 Windows FILETIME（1601-01-01 起 100ns）转换为 Unix 毫秒时间戳
pub fn filetime_to_unix_ms(filetime: u64) -> Option<i64> {
    if filetime < FILETIME_EPOCH_DIFF_100NS {
        return None;
    }
    let unix_100ns = filetime - FILETIME_EPOCH_DIFF_100NS;
    Some((unix_100ns / 10_000) as i64)
}

fn resident_value(attr_slice: &[u8]) -> Option<&[u8]> {
    if attr_slice.len() < 0x16 {
        return None;
    }
    let val_len = read_u32_le(attr_slice, 0x10).ok()? as usize;
    let val_off = read_u16_le(attr_slice, 0x14).ok()? as usize;
    let end = val_off.checked_add(val_len)?;
    attr_slice.get(val_off..end)
}

fn parse_file_name_attr(val: &[u8]) -> Option<(u8, u64, String, u64, u32, Option<i64>)> {
    if val.len() < 0x42 {
        return None;
    }
    let parent_ref = read_u64_le(val, 0x00).ok()?;
    let parent_record_number = parent_ref & 0x0000_FFFF_FFFF_FFFF;
    let modified_ms = read_u64_le(val, 0x10).ok().and_then(filetime_to_unix_ms);
    let real_size = read_u64_le(val, 0x30).ok()?;
    let file_flags = read_u32_le(val, 0x38).ok()?;
    let name_chars = val[0x40] as usize;
    let namespace = val[0x41];

    let name_bytes_end = 0x42 + name_chars * 2;
    if name_bytes_end > val.len() {
        return None;
    }
    let utf16: Vec<u16> = val[0x42..name_bytes_end]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let name = String::from_utf16_lossy(&utf16);
    Some((
        namespace,
        parent_record_number,
        name,
        real_size,
        file_flags,
        modified_ms,
    ))
}

#[inline]
fn namespace_priority(ns: u8) -> u8 {
    match ns {
        3 => 4, // Win32 + DOS
        1 => 3, // Win32
        0 => 2, // POSIX
        2 => 1, // DOS 8.3 短名（最低优先级）
        _ => 0,
    }
}

fn read_signed_le(bytes: &[u8]) -> i64 {
    let mut val = 0u64;
    for (i, &b) in bytes.iter().enumerate() {
        val |= (b as u64) << (i * 8);
    }
    // 最高有效位为 1 时做算术符号扩展
    if let Some(&last) = bytes.last() {
        if (last & 0x80) != 0 && bytes.len() < 8 {
            val |= !0u64 << (bytes.len() * 8);
        }
    }
    val as i64
}

fn read_u16_le(buf: &[u8], off: usize) -> Result<u16, NtfsParseError> {
    let slice = buf
        .get(off..off + 2)
        .ok_or(NtfsParseError::BufferTooShort)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Result<u32, NtfsParseError> {
    let slice = buf
        .get(off..off + 4)
        .ok_or(NtfsParseError::BufferTooShort)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64_le(buf: &[u8], off: usize) -> Result<u64, NtfsParseError> {
    let slice = buf
        .get(off..off + 8)
        .ok_or(NtfsParseError::BufferTooShort)?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fake_mft_record(
        record_num: u32,
        parent_num: u64,
        flags: u16,
        short_name: Option<&str>,
        long_name: &str,
        non_resident_size: Option<u64>,
        data_runs_raw: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut rec = vec![0u8; 1024];
        rec[0..4].copy_from_slice(b"FILE");
        // USA offset = 0x30 (48), count = 3 (USN + 2 个 512 字节扇区)
        rec[0x04..0x06].copy_from_slice(&48u16.to_le_bytes());
        rec[0x06..0x08].copy_from_slice(&3u16.to_le_bytes());
        // first_attr_offset = 0x38 (56)
        rec[0x14..0x16].copy_from_slice(&56u16.to_le_bytes());
        rec[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
        rec[0x2C..0x30].copy_from_slice(&record_num.to_le_bytes());

        let mut cursor = 56usize;

        // 1) $STANDARD_INFORMATION (0x10)
        {
            let attr_start = cursor;
            let val_off = 24usize;
            let val_len = 48usize;
            let attr_len = val_off + val_len;
            rec[attr_start..attr_start + 4].copy_from_slice(&ATTR_STANDARD_INFO.to_le_bytes());
            rec[attr_start + 4..attr_start + 8]
                .copy_from_slice(&(attr_len as u32).to_le_bytes());
            rec[attr_start + 8] = 0; // resident
            rec[attr_start + 0x10..attr_start + 0x14]
                .copy_from_slice(&(val_len as u32).to_le_bytes());
            rec[attr_start + 0x14..attr_start + 0x16]
                .copy_from_slice(&(val_off as u16).to_le_bytes());
            // 2025-01-01 00:00:00 UTC => 1735689600000 ms
            let ft = FILETIME_EPOCH_DIFF_100NS + 1_735_689_600_000u64 * 10_000;
            rec[attr_start + val_off + 8..attr_start + val_off + 16]
                .copy_from_slice(&ft.to_le_bytes());
            cursor += attr_len;
        }

        // 2) 可选 DOS 8.3 短名（验证解析器会优先跳过它选择 Win32 长名）
        if let Some(short) = short_name {
            cursor = append_file_name_attr(&mut rec, cursor, parent_num, short, 2);
        }
        // 3) Win32 长名
        cursor = append_file_name_attr(&mut rec, cursor, parent_num, long_name, 1);

        // 4) $DATA (0x80)
        if let Some(real_size) = non_resident_size {
            let attr_start = cursor;
            let runs = data_runs_raw.unwrap_or(&[0x00]);
            let runs_off = 0x40usize;
            let attr_len = (runs_off + runs.len() + 7) & !7;
            rec[attr_start..attr_start + 4].copy_from_slice(&ATTR_DATA.to_le_bytes());
            rec[attr_start + 4..attr_start + 8]
                .copy_from_slice(&(attr_len as u32).to_le_bytes());
            rec[attr_start + 8] = 1; // non-resident
            rec[attr_start + 9] = 0; // default unnamed stream
            rec[attr_start + 0x20..attr_start + 0x22]
                .copy_from_slice(&(runs_off as u16).to_le_bytes());
            rec[attr_start + 0x28..attr_start + 0x30]
                .copy_from_slice(&(real_size + 4096).to_le_bytes());
            rec[attr_start + 0x30..attr_start + 0x38].copy_from_slice(&real_size.to_le_bytes());
            rec[attr_start + runs_off..attr_start + runs_off + runs.len()].copy_from_slice(runs);
            cursor += attr_len;
        }

        // 结束标记 0xFFFFFFFF
        rec[cursor..cursor + 4].copy_from_slice(&ATTR_END_MARKER.to_le_bytes());

        // 写入 USA Fixup 模拟真实磁盘落盘行为
        let usn = 0x5A3Cu16.to_le_bytes();
        rec[48..50].copy_from_slice(&usn);
        // 保存两个扇区原始末尾字节并覆写为 USN
        let tail1 = [rec[510], rec[511]];
        let tail2 = [rec[1022], rec[1023]];
        rec[50..52].copy_from_slice(&tail1);
        rec[52..54].copy_from_slice(&tail2);
        rec[510..512].copy_from_slice(&usn);
        rec[1022..1024].copy_from_slice(&usn);

        rec
    }

    fn append_file_name_attr(
        rec: &mut [u8],
        start: usize,
        parent_num: u64,
        name: &str,
        namespace: u8,
    ) -> usize {
        let utf16: Vec<u16> = name.encode_utf16().collect();
        let val_off = 24usize;
        let val_len = 0x42 + utf16.len() * 2;
        let attr_len = (val_off + val_len + 7) & !7;

        rec[start..start + 4].copy_from_slice(&ATTR_FILE_NAME.to_le_bytes());
        rec[start + 4..start + 8].copy_from_slice(&(attr_len as u32).to_le_bytes());
        rec[start + 8] = 0; // resident
        rec[start + 0x10..start + 0x14].copy_from_slice(&(val_len as u32).to_le_bytes());
        rec[start + 0x14..start + 0x16].copy_from_slice(&(val_off as u16).to_le_bytes());

        let v = start + val_off;
        rec[v..v + 8].copy_from_slice(&parent_num.to_le_bytes());
        rec[v + 0x40] = utf16.len() as u8;
        rec[v + 0x41] = namespace;
        for (i, ch) in utf16.iter().enumerate() {
            rec[v + 0x42 + i * 2..v + 0x42 + i * 2 + 2].copy_from_slice(&ch.to_le_bytes());
        }
        start + attr_len
    }

    #[test]
    fn parses_ntfs_boot_sector_standard_4k_cluster() {
        let mut bpb = [0u8; 512];
        bpb[0x03..0x0B].copy_from_slice(b"NTFS    ");
        bpb[0x0B..0x0D].copy_from_slice(&512u16.to_le_bytes());
        bpb[0x0D] = 8; // 4096 bytes/cluster
        bpb[0x30..0x38].copy_from_slice(&786_432u64.to_le_bytes());
        bpb[0x40] = (-10i8) as u8; // 2^10 = 1024 bytes/record

        let parsed = parse_boot_sector(&bpb).unwrap();
        assert_eq!(parsed.bytes_per_sector, 512);
        assert_eq!(parsed.bytes_per_cluster, 4096);
        assert_eq!(parsed.mft_record_size, 1024);
        assert_eq!(parsed.mft_lcn, 786_432);
        assert_eq!(parsed.mft_start_offset(), 786_432 * 4096);
    }

    #[test]
    fn decodes_signed_and_sparse_data_runs() {
        // Run 1: header 0x21 (len=1 byte: 0x10=16, off=2 bytes: +0x0100=256) => lcn=256
        // Run 2: header 0x11 (len=1 byte: 0x08=8, off=1 byte: -16=0xF0) => lcn=240
        // Run 3: header 0x01 (len=1 byte: 0x04=4, off=0 => sparse) => lcn=None
        // End: 0x00
        let raw = [0x21, 0x10, 0x00, 0x01, 0x11, 0x08, 0xF0, 0x01, 0x04, 0x00];
        let runs = decode_data_runs(&raw).unwrap();
        assert_eq!(
            runs,
            vec![
                DataRun {
                    lcn: Some(256),
                    cluster_count: 16
                },
                DataRun {
                    lcn: Some(240),
                    cluster_count: 8
                },
                DataRun {
                    lcn: None,
                    cluster_count: 4
                },
            ]
        );
    }

    #[test]
    fn parses_mft_record_with_usa_fixup_win32_name_and_exact_size() {
        let runs = [0x21, 0x20, 0x00, 0x04, 0x00];
        let raw = build_fake_mft_record(
            42,
            5,
            MFT_FLAG_IN_USE,
            Some("VISUAL~1.EXE"),
            "VisualStudioCodeSetup.exe",
            Some(188_743_680),
            Some(&runs),
        );

        let parsed = parse_mft_record(&raw, 42, true).unwrap().unwrap();
        assert_eq!(parsed.record_number, 42);
        assert_eq!(parsed.parent_record_number, 5);
        assert_eq!(parsed.name, "VisualStudioCodeSetup.exe");
        assert_eq!(parsed.kind, EntryKind::File);
        assert_eq!(parsed.file_size, 188_743_680);
        assert_eq!(parsed.modified_unix_ms, Some(1_735_689_600_000));
        assert_eq!(
            parsed.data_runs,
            vec![DataRun {
                lcn: Some(0x0400),
                cluster_count: 0x20
            }]
        );
    }

    #[test]
    fn skips_deleted_mft_record() {
        let raw = build_fake_mft_record(99, 5, 0, None, "deleted.tmp", Some(4096), None);
        assert_eq!(parse_mft_record(&raw, 99, false).unwrap(), None);
    }
}
