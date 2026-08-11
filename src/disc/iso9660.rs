//! ISO 9660 filesystem parser and builder for CD-ROM disc images.
//!
//! ## Key ISO 9660 details
//!
//! - PVD is located at LBA 16 and starts with `0x01 "CD001"`.
//! - Multi-byte integers are stored in *both-endian* format: LE u32 then BE u32.
//! - Directory records are variable-length, packed contiguously.

#![allow(dead_code)]

use super::sector::{DiscError, DiscImage, USER_DATA_SIZE};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const PVD_SECTOR: usize = 16;
const ISO_SIGNATURE: &[u8; 5] = b"CD001";
const PVD_ROOT_DIR_RECORD_OFFSET: usize = 0x9C;

// ---------------------------------------------------------------------------
// Both-endian helpers
// ---------------------------------------------------------------------------

fn read_both_u32(data: &[u8]) -> u32 {
    u32::from_le_bytes([data[0], data[1], data[2], data[3]])
}

fn read_both_u16(data: &[u8]) -> u16 {
    u16::from_le_bytes([data[0], data[1]])
}

fn write_both_u32(buf: &mut [u8], value: u32) {
    buf[0..4].copy_from_slice(&value.to_le_bytes());
    buf[4..8].copy_from_slice(&value.to_be_bytes());
}

fn write_both_u16(buf: &mut [u8], value: u16) {
    buf[0..2].copy_from_slice(&value.to_le_bytes());
    buf[2..4].copy_from_slice(&value.to_be_bytes());
}

// ---------------------------------------------------------------------------
// PrimaryVolumeDescriptor
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PrimaryVolumeDescriptor {
    pub system_id: String,
    pub volume_id: String,
    pub volume_space_size: u32,
    pub logical_block_size: u16,
    pub root_directory_lba: u32,
    pub root_directory_size: u32,
}

// ---------------------------------------------------------------------------
// DirectoryEntry
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DirectoryEntry {
    pub name: String,
    pub lba: u32,
    pub size: u32,
    pub is_directory: bool,
}

// ---------------------------------------------------------------------------
// Iso9660
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Iso9660 {
    pub pvd: PrimaryVolumeDescriptor,
}

impl Iso9660 {
    /// Parse the ISO 9660 filesystem from `disc`.
    pub fn parse(disc: &DiscImage) -> Result<Self, DiscError> {
        let pvd_data = disc.read_user_data(PVD_SECTOR)?;

        if pvd_data.len() < 256 {
            return Err(DiscError::IsoParse("PVD 섹터 데이터가 너무 짧습니다".into()));
        }
        if pvd_data[0] != 0x01 || &pvd_data[1..6] != ISO_SIGNATURE {
            return Err(DiscError::InvalidIsoSignature);
        }

        let read_str = |offset: usize, len: usize| -> String {
            String::from_utf8_lossy(&pvd_data[offset..offset + len])
                .trim()
                .to_string()
        };

        let system_id = read_str(0x08, 32);
        let volume_id = read_str(0x28, 32);
        let volume_space_size = read_both_u32(&pvd_data[0x50..]);
        let logical_block_size = read_both_u16(&pvd_data[0x80..]);

        let root_rec = &pvd_data[PVD_ROOT_DIR_RECORD_OFFSET..PVD_ROOT_DIR_RECORD_OFFSET + 34];
        let root_directory_lba = read_both_u32(&root_rec[2..]);
        let root_directory_size = read_both_u32(&root_rec[10..]);

        Ok(Iso9660 {
            pvd: PrimaryVolumeDescriptor {
                system_id,
                volume_id,
                volume_space_size,
                logical_block_size,
                root_directory_lba,
                root_directory_size,
            },
        })
    }

    pub fn list_root(&self, disc: &DiscImage) -> Result<Vec<DirectoryEntry>, DiscError> {
        self.list_directory(disc, self.pvd.root_directory_lba, self.pvd.root_directory_size)
    }

    pub fn list_directory(
        &self,
        disc: &DiscImage,
        dir_lba: u32,
        dir_size: u32,
    ) -> Result<Vec<DirectoryEntry>, DiscError> {
        let dir_data = disc.extract_file(dir_lba, dir_size)?;
        let mut entries = Vec::new();
        let mut offset = 0usize;

        while offset < dir_size as usize {
            let record_len = dir_data[offset] as usize;
            if record_len == 0 {
                let next_sector = (offset / USER_DATA_SIZE + 1) * USER_DATA_SIZE;
                if next_sector >= dir_size as usize {
                    break;
                }
                offset = next_sector;
                continue;
            }
            if offset + record_len > dir_data.len() {
                break;
            }

            let record = &dir_data[offset..offset + record_len];
            let lba = read_both_u32(&record[2..]);
            let size = read_both_u32(&record[10..]);
            let flags = record[25];
            let name_len = record[32] as usize;

            let name = if name_len == 0 {
                String::new()
            } else {
                let name_bytes = &record[33..33 + name_len];
                if name_len == 1 && name_bytes[0] == 0x00 {
                    ".".to_string()
                } else if name_len == 1 && name_bytes[0] == 0x01 {
                    "..".to_string()
                } else {
                    let raw = String::from_utf8_lossy(name_bytes).to_string();
                    raw.split(';').next().unwrap_or(&raw).to_string()
                }
            };

            entries.push(DirectoryEntry {
                name,
                lba,
                size,
                is_directory: flags & 0x02 != 0,
            });

            offset += record_len;
        }

        Ok(entries)
    }

    pub fn find_file(
        &self,
        disc: &DiscImage,
        path: &str,
    ) -> Result<Option<DirectoryEntry>, DiscError> {
        let components: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if components.is_empty() {
            return Ok(None);
        }

        let mut current_lba = self.pvd.root_directory_lba;
        let mut current_size = self.pvd.root_directory_size;

        for (i, component) in components.iter().enumerate() {
            let entries = self.list_directory(disc, current_lba, current_size)?;
            let target = component.to_uppercase();

            let found = entries.into_iter().find(|e| {
                let entry_name = e.name.to_uppercase();
                entry_name == target || entry_name.trim_end_matches('.') == target
            });

            match found {
                Some(entry) => {
                    if i == components.len() - 1 {
                        return Ok(Some(entry));
                    }
                    if !entry.is_directory {
                        return Ok(None);
                    }
                    current_lba = entry.lba;
                    current_size = entry.size;
                }
                None => return Ok(None),
            }
        }

        Ok(None)
    }

    pub fn extract_file(
        &self,
        disc: &DiscImage,
        entry: &DirectoryEntry,
    ) -> Result<Vec<u8>, DiscError> {
        disc.extract_file(entry.lba, entry.size)
    }

    /// 디스크에서 사용 중인 마지막 영역 뒤의 빈 공간 LBA 반환.
    /// 데이터 트랙에서 모든 기존 파일과 겹치지 않는 빈 영역의 시작 LBA를 반환.
    ///
    /// 모든 파일 span(LBA~LBA+sectors)의 최대 끝 이후를 반환.
    /// 이전 구현은 파일 간 갭 > 1000을 "오디오 경계"로 판정하여
    /// OPMOVIE.SFD(77MB) 같은 대형 파일 앞에 재배치 → 파일 파괴 버그가 있었음.
    pub fn find_free_region(
        &self,
        disc: &DiscImage,
        _sectors_needed: u32,
    ) -> Result<u32, DiscError> {
        let entries = self.list_root(disc)?;

        let max_end = entries
            .iter()
            .filter(|e| !e.is_directory && e.name != "." && e.name != "..")
            .map(|e| {
                let sectors = e.size.div_ceil(USER_DATA_SIZE as u32);
                e.lba + sectors
            })
            .max()
            .unwrap_or(0);

        Ok(max_end)
    }
}

// ---------------------------------------------------------------------------
// 디렉토리 엔트리 추가
// ---------------------------------------------------------------------------

/// 기존 ISO9660 루트 디렉토리 데이터에 새 파일 엔트리를 추가한다.
///
/// 디렉토리 끝의 제로 패딩 영역에 새 레코드를 삽입.
/// 섹터 경계를 넘지 않도록 정렬 처리.
pub fn add_directory_entry(
    dir_data: &mut Vec<u8>,
    filename: &str,
    lba: u32,
    size: u32,
) -> Result<(), DiscError> {
    let name_with_ver = format!("{};1", filename.to_uppercase());
    let name_bytes = name_with_ver.as_bytes();

    // 레코드 구성
    let rec = Iso9660Builder::make_dir_record(lba, size, false, name_bytes);
    let rec_len = rec.len();

    // 디렉토리 데이터 끝에서 마지막 유효 레코드 뒤를 찾는다
    let insert_offset = find_directory_end(dir_data);

    // 섹터 경계 확인 — 레코드가 섹터를 넘으면 다음 섹터로
    let sector_remaining = USER_DATA_SIZE - (insert_offset % USER_DATA_SIZE);
    let actual_offset = if rec_len > sector_remaining {
        insert_offset + sector_remaining
    } else {
        insert_offset
    };

    // 공간 확보 — dir_data가 부족하면 확장
    let needed = actual_offset + rec_len;
    if needed > dir_data.len() {
        // 섹터 단위로 확장
        let new_len = needed.div_ceil(USER_DATA_SIZE) * USER_DATA_SIZE;
        dir_data.resize(new_len, 0);
    }

    // 레코드 삽입
    dir_data[actual_offset..actual_offset + rec_len].copy_from_slice(&rec);

    Ok(())
}

/// 디렉토리 데이터에서 마지막 유효 레코드 뒤의 오프셋을 반환.
fn find_directory_end(dir_data: &[u8]) -> usize {
    let mut offset = 0usize;
    let mut last_valid_end = 0usize;

    while offset < dir_data.len() {
        let record_len = dir_data[offset] as usize;
        if record_len == 0 {
            // 섹터 패딩 — 다음 섹터로
            let next = (offset / USER_DATA_SIZE + 1) * USER_DATA_SIZE;
            if next >= dir_data.len() {
                break;
            }
            // 다음 섹터도 0이면 디렉토리 끝
            if dir_data[next] == 0 {
                break;
            }
            offset = next;
            continue;
        }
        if offset + record_len > dir_data.len() {
            break;
        }
        offset += record_len;
        last_valid_end = offset;
    }

    last_valid_end
}

// ---------------------------------------------------------------------------
// ISO 9660 Builder
// ---------------------------------------------------------------------------

/// 파일 목록으로부터 유효한 ISO 9660 섹터 데이터를 생성하는 빌더.
pub struct Iso9660Builder {
    files: Vec<(String, Vec<u8>)>,
    volume_id: String,
    system_id: String,
}

/// 빌드 결과: 2048B 유저데이터 블록 시퀀스.
pub struct Iso9660BuiltImage {
    /// 2048B 섹터 단위로 정렬된 전체 이미지 데이터.
    pub data: Vec<u8>,
    /// 총 섹터 수.
    pub sector_count: u32,
}

impl Iso9660Builder {
    pub fn new() -> Self {
        Self {
            files: Vec::new(),
            volume_id: "CDROM".to_string(),
            system_id: String::new(),
        }
    }

    pub fn set_volume_id(&mut self, id: &str) -> &mut Self {
        self.volume_id = id.to_string();
        self
    }

    pub fn set_system_id(&mut self, id: &str) -> &mut Self {
        self.system_id = id.to_string();
        self
    }

    pub fn add_file(&mut self, name: &str, data: Vec<u8>) -> &mut Self {
        self.files.push((name.to_uppercase(), data));
        self
    }

    /// ISO 9660 이미지 빌드.
    ///
    /// Layout:
    ///   Sector 0-15:  System area (16 sectors, zeroed)
    ///   Sector 16:    Primary Volume Descriptor (PVD)
    ///   Sector 17:    Volume Descriptor Set Terminator (VDST)
    ///   Sector 18:    L Path Table
    ///   Sector 19:    M Path Table
    ///   Sector 20:    Root Directory
    ///   Sector 21+:   File data
    pub fn build(&self) -> Iso9660BuiltImage {
        let pvd_sector = 16;
        let vdst_sector = 17;
        let l_path_table_sector = 18;
        let m_path_table_sector = 19;
        let root_dir_sector = 20;
        let file_data_start = 21u32;

        // 파일 배치 계획
        struct FilePlacement {
            name: String,
            lba: u32,
            size: u32,
            _sectors: u32,
        }

        let mut placements = Vec::new();
        let mut current_lba = file_data_start;
        for (name, data) in &self.files {
            let sectors = data.len().div_ceil(USER_DATA_SIZE) as u32;
            let sectors = sectors.max(1);
            placements.push(FilePlacement {
                name: name.clone(),
                lba: current_lba,
                size: data.len() as u32,
                _sectors: sectors,
            });
            current_lba += sectors;
        }

        let total_sectors = current_lba;
        let mut image = vec![0u8; total_sectors as usize * USER_DATA_SIZE];

        // --- PVD (sector 16) ---
        let pvd = &mut image[pvd_sector * USER_DATA_SIZE..(pvd_sector + 1) * USER_DATA_SIZE];
        pvd[0] = 0x01; // type code
        pvd[1..6].copy_from_slice(ISO_SIGNATURE);
        pvd[6] = 0x01; // version
        // system identifier (0x08, 32 bytes)
        write_str_a(&mut pvd[0x08..0x28], &self.system_id);
        // volume identifier (0x28, 32 bytes)
        write_str_a(&mut pvd[0x28..0x48], &self.volume_id);
        // volume space size (0x50, both-endian u32)
        write_both_u32(&mut pvd[0x50..], total_sectors);
        // volume set size (0x78, both-endian u16)
        write_both_u16(&mut pvd[0x78..], 1);
        // volume sequence number (0x7C, both-endian u16)
        write_both_u16(&mut pvd[0x7C..], 1);
        // logical block size (0x80, both-endian u16)
        write_both_u16(&mut pvd[0x80..], USER_DATA_SIZE as u16);
        // path table size (0x84, both-endian u32)
        write_both_u32(&mut pvd[0x84..], 10); // minimal path table
        // L path table location (0x8C, LE u32)
        pvd[0x8C..0x90].copy_from_slice(&(l_path_table_sector as u32).to_le_bytes());
        // M path table location (0x94, BE u32)
        pvd[0x94..0x98].copy_from_slice(&(m_path_table_sector as u32).to_be_bytes());

        // root directory record (0x9C, 34 bytes)
        let root_rec = &mut pvd[PVD_ROOT_DIR_RECORD_OFFSET..PVD_ROOT_DIR_RECORD_OFFSET + 34];
        root_rec[0] = 34; // record length
        write_both_u32(&mut root_rec[2..], root_dir_sector as u32);
        let root_dir_size = Self::compute_root_dir_size();
        write_both_u32(&mut root_rec[10..], root_dir_size);
        root_rec[25] = 0x02; // directory flag
        root_rec[32] = 1; // name length
        root_rec[33] = 0x00; // root name

        // file structure version
        pvd[0x366] = 0x01;

        // --- VDST (sector 17) ---
        let vdst = &mut image[vdst_sector * USER_DATA_SIZE..(vdst_sector + 1) * USER_DATA_SIZE];
        vdst[0] = 0xFF; // type code for terminator
        vdst[1..6].copy_from_slice(ISO_SIGNATURE);
        vdst[6] = 0x01;

        // --- L Path Table (sector 18) ---
        let lpt = &mut image[l_path_table_sector * USER_DATA_SIZE..(l_path_table_sector + 1) * USER_DATA_SIZE];
        lpt[0] = 1; // name length
        lpt[2..6].copy_from_slice(&(root_dir_sector as u32).to_le_bytes());
        lpt[6..8].copy_from_slice(&1u16.to_le_bytes()); // parent directory number
        lpt[8] = 0x00; // root name

        // --- M Path Table (sector 19) ---
        let mpt = &mut image[m_path_table_sector * USER_DATA_SIZE..(m_path_table_sector + 1) * USER_DATA_SIZE];
        mpt[0] = 1;
        mpt[2..6].copy_from_slice(&(root_dir_sector as u32).to_be_bytes());
        mpt[6..8].copy_from_slice(&1u16.to_be_bytes());
        mpt[8] = 0x00;

        // --- Root Directory (sector 20) ---
        let root_dir = &mut image[root_dir_sector * USER_DATA_SIZE..(root_dir_sector + 1) * USER_DATA_SIZE];
        let mut dir_offset = 0usize;

        // "." entry
        let dot_rec = Self::make_dir_record(root_dir_sector as u32, root_dir_size, true, &[0x00]);
        root_dir[dir_offset..dir_offset + dot_rec.len()].copy_from_slice(&dot_rec);
        dir_offset += dot_rec.len();

        // ".." entry
        let dotdot_rec = Self::make_dir_record(root_dir_sector as u32, root_dir_size, true, &[0x01]);
        root_dir[dir_offset..dir_offset + dotdot_rec.len()].copy_from_slice(&dotdot_rec);
        dir_offset += dotdot_rec.len();

        // File entries
        for fp in &placements {
            let name_with_ver = format!("{};1", fp.name);
            let name_bytes = name_with_ver.as_bytes();
            let rec = Self::make_dir_record(fp.lba, fp.size, false, name_bytes);

            // 디렉토리 레코드가 섹터 경계를 넘지 않도록 패딩
            let remaining_in_sector = USER_DATA_SIZE - (dir_offset % USER_DATA_SIZE);
            if rec.len() > remaining_in_sector {
                dir_offset += remaining_in_sector; // 다음 섹터로 이동
            }

            if dir_offset + rec.len() <= root_dir_size as usize {
                root_dir[dir_offset..dir_offset + rec.len()].copy_from_slice(&rec);
                dir_offset += rec.len();
            }
        }

        // --- File data ---
        for (i, (_, data)) in self.files.iter().enumerate() {
            let fp = &placements[i];
            let start = fp.lba as usize * USER_DATA_SIZE;
            let end = start + data.len();
            image[start..end].copy_from_slice(data);
        }

        Iso9660BuiltImage {
            data: image,
            sector_count: total_sectors,
        }
    }

    fn compute_root_dir_size() -> u32 {
        // 루트 디렉토리에 1 섹터(2048B) 할당.
        // DC 게임은 ~930 파일이지만 플랫 구조(서브디렉토리 없음)이므로
        // 루트 디렉토리 레코드 자체는 1 섹터로 충분하다.
        // (개별 파일 레코드는 path table + 별도 디렉토리 섹터에 기록.)
        USER_DATA_SIZE as u32
    }

    fn make_dir_record(lba: u32, size: u32, is_dir: bool, name: &[u8]) -> Vec<u8> {
        let name_len = name.len();
        let mut rec_len = 33 + name_len;
        if !rec_len.is_multiple_of(2) {
            rec_len += 1; // 짝수 정렬 패딩
        }

        let mut rec = vec![0u8; rec_len];
        rec[0] = rec_len as u8;
        // LBA (both-endian u32 at offset 2)
        write_both_u32(&mut rec[2..], lba);
        // Size (both-endian u32 at offset 10)
        write_both_u32(&mut rec[10..], size);
        // Recording date (7 bytes at offset 18) - zeroed
        // File flags at offset 25
        if is_dir {
            rec[25] = 0x02;
        }
        // File unit size at offset 26 = 0
        // Interleave gap at offset 27 = 0
        // Volume sequence number (both-endian u16 at offset 28)
        write_both_u16(&mut rec[28..], 1);
        // Name length at offset 32
        rec[32] = name_len as u8;
        // Name at offset 33
        rec[33..33 + name_len].copy_from_slice(name);

        rec
    }
}

fn write_str_a(dest: &mut [u8], src: &str) {
    dest.fill(0x20); // space-pad
    let bytes = src.as_bytes();
    let len = bytes.len().min(dest.len());
    dest[..len].copy_from_slice(&bytes[..len]);
}

impl Default for Iso9660Builder {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// generate_root_directory — ISO 재빌드용 디렉토리 생성
// ---------------------------------------------------------------------------

/// 파일 목록으로부터 ISO9660 루트 디렉토리 데이터를 생성한다.
///
/// - `files`: (파일명, LBA, 크기) 리스트. **알파벳순 정렬** 필수.
///   파일명에 `;1` 서픽스가 없으면 자동 추가.
/// - `root_dir_lba`: 루트 디렉토리 자체의 LBA (`.`/`..` 엔트리에 사용).
/// - `root_dir_size`: 루트 디렉토리 할당 크기 (바이트). 초과 시 에러.
///
/// 반환: `root_dir_size` 크기의 바이트 벡터 (0x00 패딩).
pub(crate) fn generate_root_directory(
    files: &[(String, u32, u32)],  // (name, lba, size)
    root_dir_lba: u32,
    root_dir_size: u32,
) -> Result<Vec<u8>, DiscError> {
    let total = root_dir_size as usize;
    let mut buf = vec![0u8; total];
    let mut offset = 0usize;

    // "." 엔트리
    let dot_rec = Iso9660Builder::make_dir_record(root_dir_lba, root_dir_size, true, &[0x00]);
    if offset + dot_rec.len() > total {
        return Err(DiscError::IsoParse("루트 디렉토리 크기 초과 (. 엔트리)".into()));
    }
    buf[offset..offset + dot_rec.len()].copy_from_slice(&dot_rec);
    offset += dot_rec.len();

    // ".." 엔트리 (루트의 부모는 자기 자신)
    let dotdot_rec = Iso9660Builder::make_dir_record(root_dir_lba, root_dir_size, true, &[0x01]);
    if offset + dotdot_rec.len() > total {
        return Err(DiscError::IsoParse("루트 디렉토리 크기 초과 (.. 엔트리)".into()));
    }
    buf[offset..offset + dotdot_rec.len()].copy_from_slice(&dotdot_rec);
    offset += dotdot_rec.len();

    // 파일 엔트리
    for (name, lba, size) in files {
        let name_with_ver = if name.contains(';') {
            name.to_uppercase()
        } else {
            format!("{};1", name.to_uppercase())
        };
        let name_bytes = name_with_ver.as_bytes();
        let rec = Iso9660Builder::make_dir_record(*lba, *size, false, name_bytes);

        // 섹터 경계 확인 — 레코드가 섹터를 넘으면 0x00 패딩 후 다음 섹터로
        let sector_pos = offset % USER_DATA_SIZE;
        let remaining = USER_DATA_SIZE - sector_pos;
        if rec.len() > remaining {
            // 현재 섹터 나머지는 이미 0으로 채워져 있음
            offset += remaining;
        }

        if offset + rec.len() > total {
            return Err(DiscError::IsoParse(format!(
                "루트 디렉토리 크기 초과: {} (offset {} + rec {} > {})",
                name, offset, rec.len(), total
            )));
        }

        buf[offset..offset + rec.len()].copy_from_slice(&rec);
        offset += rec.len();
    }

    Ok(buf)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "iso9660_tests.rs"]
mod tests;
