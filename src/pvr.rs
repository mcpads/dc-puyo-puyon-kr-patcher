//! PVR (PowerVR) 텍스처 파서 및 PNG 변환.

use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum PvrError {
    #[error("PVRT 매직을 찾을 수 없습니다")]
    NoPvrtMagic,
    #[error("데이터가 너무 짧습니다 (크기: {0})")]
    TooShort(usize),
    #[error("지원하지 않는 픽셀 포맷: 0x{0:02X}")]
    UnsupportedPixelFormat(u8),
    #[error("지원하지 않는 텍스처 타입: 0x{0:02X}")]
    UnsupportedTextureType(u8),
    #[error("디코딩 미지원 조합: pixel_format={0:?}, texture_type={1:?} (팔레트 필요 시 decode_rgba_with_palette 사용)")]
    UnsupportedForDecode(PixelFormat, TextureType),
    #[error("PNG 인코딩 실패: {0}")]
    PngEncode(String),
    #[error("PNG 로드 실패: {0}")]
    PngLoad(String),
    #[error("IO 오류: {0}")]
    Io(#[from] std::io::Error),
}

/// PVR 픽셀 포맷.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Argb1555 = 0x00,
    Rgb565 = 0x01,
    Argb4444 = 0x02,
    Pal4bpp = 0x05,
    Pal8bpp = 0x06,
}

impl PixelFormat {
    fn from_byte(b: u8) -> Result<Self, PvrError> {
        match b {
            0x00 => Ok(Self::Argb1555),
            0x01 => Ok(Self::Rgb565),
            0x02 => Ok(Self::Argb4444),
            0x05 => Ok(Self::Pal4bpp),
            0x06 => Ok(Self::Pal8bpp),
            _ => Err(PvrError::UnsupportedPixelFormat(b)),
        }
    }

    /// 픽셀당 비트 수.
    #[allow(dead_code)]
    pub fn bpp(&self) -> usize {
        match self {
            Self::Argb1555 | Self::Rgb565 | Self::Argb4444 => 16,
            Self::Pal8bpp => 8,
            Self::Pal4bpp => 4,
        }
    }
}

/// PVR 텍스처 데이터 타입.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureType {
    SquareTwiddled = 0x01,
    Rectangle = 0x09,
    RectangleTwiddled = 0x0B,
    /// 팔레트 + twiddled (8bpp).
    Pal8bppTwiddled = 0x07,
    /// 팔레트 + twiddled (4bpp).
    Pal4bppTwiddled = 0x08,
}

impl TextureType {
    fn from_byte(b: u8) -> Result<Self, PvrError> {
        match b {
            0x01 => Ok(Self::SquareTwiddled),
            0x09 => Ok(Self::Rectangle),
            0x0B => Ok(Self::RectangleTwiddled),
            0x07 => Ok(Self::Pal8bppTwiddled),
            0x08 => Ok(Self::Pal4bppTwiddled),
            _ => Err(PvrError::UnsupportedTextureType(b)),
        }
    }

    pub fn is_twiddled(&self) -> bool {
        matches!(
            self,
            Self::SquareTwiddled
                | Self::RectangleTwiddled
                | Self::Pal8bppTwiddled
                | Self::Pal4bppTwiddled
        )
    }
}

/// 파싱된 PVR 텍스처.
#[derive(Debug)]
pub struct PvrTexture {
    #[allow(dead_code)]
    pub global_index: Option<u32>,
    pub pixel_format: PixelFormat,
    pub texture_type: TextureType,
    pub width: u32,
    pub height: u32,
    /// PVRT 헤더 이후 원시 텍스처 데이터.
    pub data: Vec<u8>,
}

impl PvrTexture {
    /// PVR 바이너리 데이터에서 파싱.
    pub fn parse(raw: &[u8]) -> Result<Self, PvrError> {
        if raw.len() < 16 {
            return Err(PvrError::TooShort(raw.len()));
        }

        let (global_index, pvrt_offset) = if &raw[0..4] == b"GBIX" {
            let gbix_len = u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize;
            let gi = u32::from_le_bytes(raw[8..12].try_into().unwrap());
            let offset = 8 + gbix_len;
            if offset > raw.len() {
                return Err(PvrError::TooShort(raw.len()));
            }
            (Some(gi), offset)
        } else if &raw[0..4] == b"PVRT" {
            (None, 0)
        } else {
            return Err(PvrError::NoPvrtMagic);
        };

        let pvrt = &raw[pvrt_offset..];
        if pvrt.len() < 16 || &pvrt[0..4] != b"PVRT" {
            return Err(PvrError::NoPvrtMagic);
        }

        let data_size = u32::from_le_bytes(pvrt[4..8].try_into().unwrap()) as usize;
        let texture_type = TextureType::from_byte(pvrt[9])?;
        // 팔레트 텍스처(0x07/0x08)의 pixel_format 바이트는 팔레트 자체의 색상 포맷을 의미.
        // 실제 픽셀은 8bpp/4bpp 인덱스이므로 texture_type에 따라 결정.
        let pixel_format = match texture_type {
            TextureType::Pal8bppTwiddled => PixelFormat::Pal8bpp,
            TextureType::Pal4bppTwiddled => PixelFormat::Pal4bpp,
            _ => PixelFormat::from_byte(pvrt[8])?,
        };
        let width = u16::from_le_bytes(pvrt[12..14].try_into().unwrap()) as u32;
        let height = u16::from_le_bytes(pvrt[14..16].try_into().unwrap()) as u32;

        let tex_data_start = pvrt_offset + 16;
        let tex_data_end = (pvrt_offset + 8 + data_size).min(raw.len());
        let data = raw[tex_data_start..tex_data_end].to_vec();

        Ok(Self {
            global_index,
            pixel_format,
            texture_type,
            width,
            height,
            data,
        })
    }

    /// 팔레트 기반 텍스처인지 확인.
    pub fn requires_palette(&self) -> bool {
        matches!(
            self.texture_type,
            TextureType::Pal8bppTwiddled | TextureType::Pal4bppTwiddled
        )
    }

    /// 텍스처를 RGBA8888 픽셀 배열로 디코딩.
    ///
    /// 팔레트 기반 텍스처(8bpp/4bpp Twiddled)는 외부 팔레트 없이
    /// 디코딩할 수 없으므로 에러를 반환한다.
    /// 팔레트 텍스처는 `decode_rgba_with_palette()`를 사용할 것.
    pub fn decode_rgba(&self) -> Result<Vec<u8>, PvrError> {
        if self.requires_palette() {
            return Err(PvrError::UnsupportedForDecode(
                self.pixel_format,
                self.texture_type,
            ));
        }
        let w = self.width as usize;
        let h = self.height as usize;
        let mut rgba = vec![0u8; w * h * 4];

        // 16bpp 포맷별 픽셀 변환 함수 선택
        let pixel_fn: fn(u16) -> (u8, u8, u8, u8) = match self.pixel_format {
            PixelFormat::Argb1555 => argb1555_to_rgba,
            PixelFormat::Rgb565 => |p| { let (r, g, b) = rgb565_to_rgb(p); (r, g, b, 255) },
            PixelFormat::Argb4444 => argb4444_to_rgba,
            _ => {
                return Err(PvrError::UnsupportedForDecode(
                    self.pixel_format,
                    self.texture_type,
                ));
            }
        };
        let use_twiddle = self.texture_type.is_twiddled();

        decode_pixels(w, h, &self.data, pixel_fn, use_twiddle, &mut rgba);

        Ok(rgba)
    }

    /// 8bpp 팔레트 텍스처를 외부 팔레트로 RGBA 디코딩.
    ///
    /// palette: 256 entries, 각 (R, G, B, A).
    pub fn decode_rgba_with_palette(
        &self,
        palette: &[(u8, u8, u8, u8); 256],
    ) -> Result<Vec<u8>, PvrError> {
        let w = self.width as usize;
        let h = self.height as usize;
        let mut rgba = vec![0u8; w * h * 4];

        match self.texture_type {
            TextureType::Pal8bppTwiddled => {
                for y in 0..h {
                    for x in 0..w {
                        let ti = twiddle_index(x, y);
                        if ti >= self.data.len() {
                            break;
                        }
                        let idx = self.data[ti] as usize;
                        let (r, g, b, a) = palette[idx];
                        let out = (y * w + x) * 4;
                        rgba[out] = r;
                        rgba[out + 1] = g;
                        rgba[out + 2] = b;
                        rgba[out + 3] = a;
                    }
                }
            }
            _ => {
                return Err(PvrError::UnsupportedForDecode(
                    self.pixel_format,
                    self.texture_type,
                ));
            }
        }

        Ok(rgba)
    }

    /// PNG 파일로 저장. 팔레트 기반 텍스처는 에러 반환.
    pub fn save_png(&self, path: &Path) -> Result<(), PvrError> {
        let rgba = self.decode_rgba()?;
        let file = std::fs::File::create(path)?;
        let w = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(w, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| PvrError::PngEncode(e.to_string()))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| PvrError::PngEncode(e.to_string()))?;
        Ok(())
    }

    /// RGBA 버퍼의 특정 영역을 PNG로 저장.
    pub fn save_rgba_region_png(
        rgba: &[u8],
        full_width: u32,
        region_x: u32,
        region_y: u32,
        region_w: u32,
        region_h: u32,
        path: &Path,
    ) -> Result<(), PvrError> {
        let fw = full_width as usize;
        let rw = region_w as usize;
        let rh = region_h as usize;
        let rx = region_x as usize;
        let ry = region_y as usize;

        let mut region_data = vec![0u8; rw * rh * 4];
        for y in 0..rh {
            let src_start = ((ry + y) * fw + rx) * 4;
            let dst_start = y * rw * 4;
            region_data[dst_start..dst_start + rw * 4]
                .copy_from_slice(&rgba[src_start..src_start + rw * 4]);
        }

        let file = std::fs::File::create(path)?;
        let w = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(w, region_w, region_h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| PvrError::PngEncode(e.to_string()))?;
        writer
            .write_image_data(&region_data)
            .map_err(|e| PvrError::PngEncode(e.to_string()))?;
        Ok(())
    }

    /// RGBA 영역이 비어있는지 확인 (모든 픽셀 알파 == 0).
    pub fn is_region_empty(
        rgba: &[u8],
        full_width: u32,
        region_x: u32,
        region_y: u32,
        region_w: u32,
        region_h: u32,
    ) -> bool {
        let fw = full_width as usize;
        let rw = region_w as usize;
        let rh = region_h as usize;
        let rx = region_x as usize;
        let ry = region_y as usize;

        for y in 0..rh {
            for x in 0..rw {
                let offset = ((ry + y) * fw + (rx + x)) * 4;
                if rgba[offset + 3] != 0 {
                    return false;
                }
            }
        }
        true
    }

    /// 포맷 요약 문자열.
    pub fn format_summary(&self) -> String {
        format!(
            "{}x{} {:?} {:?} (data: {} bytes)",
            self.width,
            self.height,
            self.pixel_format,
            self.texture_type,
            self.data.len()
        )
    }
}

/// Morton/Z-order twiddling: (x, y) → 인터리브 인덱스.
pub fn twiddle_index(x: usize, y: usize) -> usize {
    let mut idx = 0;
    let mut bit = 0;
    let mut xx = x;
    let mut yy = y;
    while xx > 0 || yy > 0 {
        idx |= (xx & 1) << (bit * 2 + 1);
        idx |= (yy & 1) << (bit * 2);
        xx >>= 1;
        yy >>= 1;
        bit += 1;
    }
    idx
}

/// 16bpp 텍스처의 공통 디코딩 루프.
///
/// `pixel_fn`으로 u16 → (R,G,B,A) 변환, `use_twiddle`로 좌표 매핑 방식을 선택한다.
fn decode_pixels(
    w: usize,
    h: usize,
    data: &[u8],
    pixel_fn: fn(u16) -> (u8, u8, u8, u8),
    use_twiddle: bool,
    rgba: &mut [u8],
) {
    for y in 0..h {
        for x in 0..w {
            let idx = if use_twiddle {
                twiddle_index(x, y) * 2
            } else {
                (y * w + x) * 2
            };
            if idx + 1 >= data.len() {
                break;
            }
            let pixel = u16::from_le_bytes([data[idx], data[idx + 1]]);
            let (r, g, b, a) = pixel_fn(pixel);
            let out = (y * w + x) * 4;
            rgba[out] = r;
            rgba[out + 1] = g;
            rgba[out + 2] = b;
            rgba[out + 3] = a;
        }
    }
}

/// RGBA → ARGB1555 변환.
pub(crate) fn rgba_to_argb1555(r: u8, g: u8, b: u8, a: u8) -> u16 {
    let a_bit = if a >= 128 { 1u16 } else { 0u16 };
    let r5 = (r as u16 >> 3) & 0x1F;
    let g5 = (g as u16 >> 3) & 0x1F;
    let b5 = (b as u16 >> 3) & 0x1F;
    (a_bit << 15) | (r5 << 10) | (g5 << 5) | b5
}

pub(crate) fn argb1555_to_rgba(pixel: u16) -> (u8, u8, u8, u8) {
    let a = if pixel & 0x8000 != 0 { 255 } else { 0 };
    let r = ((pixel >> 10) & 0x1F) as u8;
    let g = ((pixel >> 5) & 0x1F) as u8;
    let b = (pixel & 0x1F) as u8;
    // 5비트 → 8비트 확장
    let r = (r << 3) | (r >> 2);
    let g = (g << 3) | (g >> 2);
    let b = (b << 3) | (b >> 2);
    (r, g, b, a)
}

fn rgb565_to_rgb(pixel: u16) -> (u8, u8, u8) {
    let r = ((pixel >> 11) & 0x1F) as u8;
    let g = ((pixel >> 5) & 0x3F) as u8;
    let b = (pixel & 0x1F) as u8;
    let r = (r << 3) | (r >> 2);
    let g = (g << 2) | (g >> 4);
    let b = (b << 3) | (b >> 2);
    (r, g, b)
}

fn argb4444_to_rgba(pixel: u16) -> (u8, u8, u8, u8) {
    let a = ((pixel >> 12) & 0xF) as u8;
    let r = ((pixel >> 8) & 0xF) as u8;
    let g = ((pixel >> 4) & 0xF) as u8;
    let b = (pixel & 0xF) as u8;
    (r | (r << 4), g | (g << 4), b | (b << 4), a | (a << 4))
}

// ── 8bpp 팔레트 인코딩 (중앙 관리) ──

/// ARGB1555 팔레트 (256 entries). (R, G, B, A) 튜플.
pub type Palette256 = [(u8, u8, u8, u8); 256];

/// 1ST_READ.BIN 내 FONTDRAW/MODE_KAN 팔레트 오프셋.
pub const PALETTE_OFFSET: usize = 0x124340;

/// ARGB1555 원시 데이터(512 bytes)에서 팔레트 256개를 디코딩.
/// 주의: FONTDRAW/MODE_KAN 전용. MODE01-04/OPTION24에는 `mode_encode_palette()` 사용.
pub fn decode_palette(bin: &[u8]) -> Result<Palette256, PvrError> {
    let required = PALETTE_OFFSET + 256 * 2;
    if bin.len() < required {
        return Err(PvrError::TooShort(bin.len()));
    }
    let mut pal = [(0u8, 0u8, 0u8, 0u8); 256];
    for (i, entry) in pal.iter_mut().enumerate() {
        let off = PALETTE_OFFSET + i * 2;
        let val = u16::from_le_bytes([bin[off], bin[off + 1]]);
        let a = if val & 0x8000 != 0 { 255 } else { 0 };
        let r = ((val >> 10) & 0x1F) as u32 * 255 / 31;
        let g = ((val >> 5) & 0x1F) as u32 * 255 / 31;
        let b = (val & 0x1F) as u32 * 255 / 31;
        *entry = (r as u8, g as u8, b as u8, a);
    }
    Ok(pal)
}

/// MODE/Subtitle 텍스처 인코딩용 팔레트.
///
/// JP 원본 MODE01-04, OPTION24_1/2는 인덱스 0(투명)과
/// 48-53(흰→검정 텍스트 그라데이션)만 사용한다.
/// 게임 런타임 팔레트가 48=순백, 53=순흑으로 매핑하므로,
/// 인코딩 시 이 인덱스에 정확히 맞추어야 한다.
///
/// 0x124340 팔레트는 FONTDRAW/MODE_KAN용이며, 인덱스 1과 48이
/// 동일 색상(213,213,213)이라 nearest_palette_index가 잘못된
/// 인덱스(1)를 선택하여 회색 렌더링 버그를 유발했다.
pub fn mode_encode_palette() -> Palette256 {
    let mut pal = [(0u8, 0u8, 0u8, 0u8); 256];
    pal[48] = (255, 255, 255, 255);
    pal[49] = (204, 204, 204, 255);
    pal[50] = (153, 153, 153, 255);
    pal[51] = (102, 102, 102, 255);
    pal[52] = (51, 51, 51, 255);
    pal[53] = (0, 0, 0, 255);
    pal
}

/// OPTION24 텍스처 인코딩용 팔레트.
///
/// JP 원본 OPTION24_1/2는 인덱스 54(흰/채움)~72(검정/윤곽선)를 사용.
/// MODE 텍스처(48-53)와 다른 팔레트 뱅크를 사용하므로 별도 정의.
pub fn option24_encode_palette() -> Palette256 {
    let mut pal = [(0u8, 0u8, 0u8, 0u8); 256];
    // 인덱스 54-72: 흰→검정 19단계 선형 그라데이션
    for i in 0..=18u8 {
        let brightness = 255 - (i as u16 * 255 / 18) as u8;
        pal[(54 + i) as usize] = (brightness, brightness, brightness, 255);
    }
    pal
}

/// RGBA 픽셀에 가장 가까운 팔레트 인덱스를 찾는다.
/// alpha < 128이면 인덱스 0 (투명).
pub fn nearest_palette_index(r: u8, g: u8, b: u8, a: u8, palette: &Palette256) -> u8 {
    if a < 128 {
        return 0;
    }
    let mut best_idx = 0u8;
    let mut best_dist = u32::MAX;
    for (i, &(pr, pg, pb, pa)) in palette.iter().enumerate() {
        if pa == 0 {
            continue;
        }
        let dr = r as i32 - pr as i32;
        let dg = g as i32 - pg as i32;
        let db = b as i32 - pb as i32;
        let dist = (dr * dr + dg * dg + db * db) as u32;
        if dist < best_dist {
            best_dist = dist;
            best_idx = i as u8;
        }
    }
    best_idx
}

/// RGBA → PVR(ARGB4444 Rectangle, type=0x09) 바이트.
///
/// GBIX(16B) + PVRT 헤더 + 픽셀 데이터 (w×h×2B).
pub fn encode_pvr_argb4444_rect(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let pixel_count = w * h;
    let pixel_data_size = pixel_count * 2;
    let pvrt_total = 8 + pixel_data_size; // PVRT 헤더 필드(8B) + 픽셀 데이터

    let mut buf = Vec::with_capacity(16 + 16 + pixel_data_size);
    // GBIX 헤더
    buf.extend_from_slice(b"GBIX");
    buf.extend_from_slice(&8u32.to_le_bytes()); // GBIX data size
    buf.extend_from_slice(&0u64.to_le_bytes()); // GBIX ID = 0
    // PVRT 헤더
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    buf.push(0x02); // pixel_format: ARGB4444
    buf.push(0x09); // texture_type: Rectangle
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(w as u16).to_le_bytes());
    buf.extend_from_slice(&(h as u16).to_le_bytes());
    // 픽셀 데이터 (ARGB4444, scanline 순서)
    for i in 0..pixel_count {
        let si = i * 4;
        let r = (rgba[si] >> 4) as u16;
        let g = (rgba[si + 1] >> 4) as u16;
        let b = (rgba[si + 2] >> 4) as u16;
        let a = (rgba[si + 3] >> 4) as u16;
        let pixel = (a << 12) | (r << 8) | (g << 4) | b;
        buf.extend_from_slice(&pixel.to_le_bytes());
    }
    buf
}

/// RGBA → PVR(8bpp Paletted Twiddled, type=0x07) 바이트.
pub fn encode_pvr_pal8_twiddled(rgba: &[u8], w: usize, h: usize, palette: &Palette256) -> Vec<u8> {
    let pixel_count = w * h;
    let data_size = pixel_count;
    let pvrt_total = 8 + data_size;

    let mut buf = Vec::with_capacity(16 + data_size);
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    buf.push(0x00); // pixel_format: ARGB1555 (팔레트 포맷)
    buf.push(0x07); // texture_type: Pal8bppTwiddled
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(w as u16).to_le_bytes());
    buf.extend_from_slice(&(h as u16).to_le_bytes());

    let mut indices = vec![0u8; pixel_count];
    for y in 0..h {
        for x in 0..w {
            let si = (y * w + x) * 4;
            let idx = nearest_palette_index(
                rgba[si], rgba[si + 1], rgba[si + 2], rgba[si + 3],
                palette,
            );
            let ti = twiddle_index(x, y);
            if ti < pixel_count {
                indices[ti] = idx;
            }
        }
    }
    buf.extend_from_slice(&indices);
    buf
}

/// RGBA 버퍼 + 크기 정보를 묶은 캔버스.
///
/// `render_outlined_glyph`, `render_glyph_3d` 등 렌더링 함수에서
/// `(rgba, img_w, img_h)` 3개 인자를 1개로 줄인다.
pub(crate) struct RgbaCanvas<'a> {
    pub data: &'a mut [u8],
    pub width: usize,
    pub height: usize,
}

impl<'a> RgbaCanvas<'a> {
    /// 새 캔버스 생성.
    pub fn new(data: &'a mut [u8], width: usize, height: usize) -> Self {
        Self { data, width, height }
    }

    /// 동일 데이터에서 새 캔버스 생성 (borrow 해소 후 재사용).
    pub(crate) fn reborrow(&mut self) -> RgbaCanvas<'_> {
        RgbaCanvas {
            data: &mut *self.data,
            width: self.width,
            height: self.height,
        }
    }
}

/// 단일 글리프를 윤곽선+채움으로 RGBA 버퍼에 렌더링한다.
///
/// alpha map → dilate outline → composite 알고리즘의 단일 구현.
/// font.rs, option.rs, option_title.rs에서 공유.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_outlined_glyph(
    canvas: &mut RgbaCanvas,
    gx: i32,
    gy: i32,
    bitmap: &[u8],
    gw: i32,
    gh: i32,
    fill_color: (u8, u8, u8),
    outline_color: (u8, u8, u8),
    outline_r: i32,
    alpha_thresh: u8,
) {
    let img_w = canvas.width;
    let img_h = canvas.height;
    let rgba = &mut *canvas.data;
    // 알파 맵 생성
    let mut alpha = vec![false; (gw * gh) as usize];
    for i in 0..(gw * gh) as usize {
        alpha[i] = bitmap[i] > alpha_thresh;
    }

    // 윤곽선
    for by in -outline_r..gh + outline_r {
        for bx in -outline_r..gw + outline_r {
            let px = gx + bx;
            let py = gy + by;
            if px < 0 || px >= img_w as i32 || py < 0 || py >= img_h as i32 {
                continue;
            }
            if bx >= 0 && bx < gw && by >= 0 && by < gh && alpha[(by * gw + bx) as usize] {
                continue;
            }
            let mut hit = false;
            'scan: for dy in -outline_r..=outline_r {
                for dx in -outline_r..=outline_r {
                    if dx * dx + dy * dy > outline_r * outline_r {
                        continue;
                    }
                    let nx = bx + dx;
                    let ny = by + dy;
                    if nx >= 0 && nx < gw && ny >= 0 && ny < gh
                        && alpha[(ny * gw + nx) as usize]
                    {
                        hit = true;
                        break 'scan;
                    }
                }
            }
            if hit {
                let idx = (py as usize * img_w + px as usize) * 4;
                if idx + 3 < rgba.len() {
                    rgba[idx] = outline_color.0;
                    rgba[idx + 1] = outline_color.1;
                    rgba[idx + 2] = outline_color.2;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }

    // 본체
    for by in 0..gh {
        for bx in 0..gw {
            if !alpha[(by * gw + bx) as usize] {
                continue;
            }
            let px = gx + bx;
            let py = gy + by;
            if px < 0 || px >= img_w as i32 || py < 0 || py >= img_h as i32 {
                continue;
            }
            let idx = (py as usize * img_w + px as usize) * 4;
            if idx + 3 < rgba.len() {
                rgba[idx] = fill_color.0;
                rgba[idx + 1] = fill_color.1;
                rgba[idx + 2] = fill_color.2;
                rgba[idx + 3] = 255;
            }
        }
    }
}

/// 3D 효과 글리프 렌더링 설정.
///
/// 드롭 섀도우 + 아웃라인 + 본체 fill의 3레이어 렌더링.
/// option_title, system_texture 등 입체감이 필요한 모든 곳에서 사용.
pub struct GlyphStyle3D {
    /// 본체 채움색 (R, G, B).
    pub fill: (u8, u8, u8),
    /// 아웃라인색 (R, G, B).
    pub outline: (u8, u8, u8),
    /// 아웃라인 반경 (px).
    pub outline_r: i32,
    /// 드롭 섀도우색 (R, G, B). None이면 섀도우 없음.
    pub shadow: Option<(u8, u8, u8)>,
    /// 드롭 섀도우 오프셋 (dx, dy). 양수 = 우하단.
    pub shadow_offset: (i32, i32),
    /// 드롭 섀도우 아웃라인 반경 (px). 본체 outline_r과 별도.
    pub shadow_outline_r: i32,
    /// 상단 하이라이트 (위에서 빛 비추는 효과). None이면 단색 fill.
    /// (highlight_color, highlight_ratio) — 상단 ratio% 영역에 highlight_color 블렌딩.
    pub highlight: Option<((u8, u8, u8), f32)>,
    /// 알파 임계값.
    pub alpha_thresh: u8,
}

impl Default for GlyphStyle3D {
    fn default() -> Self {
        Self {
            fill: (255, 255, 255),
            outline: (0, 0, 0),
            outline_r: 2,
            shadow: None,
            shadow_offset: (2, 2),
            shadow_outline_r: 3,
            highlight: None,
            alpha_thresh: 32,
        }
    }
}

/// 3D 효과 글리프 렌더링 (드롭 섀도우 + 아웃라인 + 본체).
///
/// painter's algorithm: 뒤→앞 순서로 렌더링.
///   1. 드롭 섀도우 (shadow + shadow_outline_r, 오프셋 적용)
///   2. 아웃라인 (outline + outline_r)
///   3. 본체 fill
pub(crate) fn render_glyph_3d(
    canvas: &mut RgbaCanvas,
    gx: i32,
    gy: i32,
    bitmap: &[u8],
    gw: i32,
    gh: i32,
    style: &GlyphStyle3D,
) {
    let img_w = canvas.width;
    let img_h = canvas.height;

    // Layer 0: 드롭 섀도우
    if let Some(shadow_color) = style.shadow {
        let sx = gx + style.shadow_offset.0;
        let sy = gy + style.shadow_offset.1;
        render_outlined_glyph(
            canvas, sx, sy, bitmap, gw, gh,
            shadow_color, shadow_color, style.shadow_outline_r, style.alpha_thresh,
        );
    }

    // Layer 1: 아웃라인 + 본체
    if let Some((hi_color, hi_ratio)) = style.highlight {
        // 하이라이트 그라데이션 — 아웃라인은 기존 방식, fill은 Y 기반 색상 보간
        let rgba = &mut *canvas.data;

        // 알파 맵
        let mut alpha = vec![false; (gw * gh) as usize];
        for i in 0..(gw * gh) as usize {
            alpha[i] = bitmap[i] > style.alpha_thresh;
        }

        // 아웃라인
        let r = style.outline_r;
        for by in -r..gh + r {
            for bx in -r..gw + r {
                let px = gx + bx;
                let py = gy + by;
                if px < 0 || px >= img_w as i32 || py < 0 || py >= img_h as i32 { continue; }
                if bx >= 0 && bx < gw && by >= 0 && by < gh && alpha[(by * gw + bx) as usize] { continue; }
                let mut hit = false;
                'scan: for dy in -r..=r {
                    for dx in -r..=r {
                        if dx * dx + dy * dy > r * r { continue; }
                        let nx = bx + dx;
                        let ny = by + dy;
                        if nx >= 0 && nx < gw && ny >= 0 && ny < gh && alpha[(ny * gw + nx) as usize] {
                            hit = true;
                            break 'scan;
                        }
                    }
                }
                if hit {
                    let idx = (py as usize * img_w + px as usize) * 4;
                    if idx + 3 < rgba.len() {
                        rgba[idx] = style.outline.0;
                        rgba[idx + 1] = style.outline.1;
                        rgba[idx + 2] = style.outline.2;
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }

        // 본체 fill — Y 기반 하이라이트 그라데이션
        //   상단 hi_ratio: fill → hi_color 블렌딩 (상단일수록 밝게)
        //   하단: fill 원본
        for by in 0..gh {
            let t = by as f32 / gh.max(1) as f32; // 0.0=상단 1.0=하단
            let blend = if t < hi_ratio {
                // 상단 영역: 0→hi_ratio 구간에서 하이라이트 강도 1.0→0.0
                1.0 - (t / hi_ratio)
            } else {
                0.0
            };

            let cr = (style.fill.0 as f32 + (hi_color.0 as f32 - style.fill.0 as f32) * blend * 0.5).clamp(0.0, 255.0) as u8;
            let cg = (style.fill.1 as f32 + (hi_color.1 as f32 - style.fill.1 as f32) * blend * 0.5).clamp(0.0, 255.0) as u8;
            let cb = (style.fill.2 as f32 + (hi_color.2 as f32 - style.fill.2 as f32) * blend * 0.5).clamp(0.0, 255.0) as u8;

            for bx in 0..gw {
                if !alpha[(by * gw + bx) as usize] { continue; }
                let px = gx + bx;
                let py = gy + by;
                if px < 0 || px >= img_w as i32 || py < 0 || py >= img_h as i32 { continue; }
                let idx = (py as usize * img_w + px as usize) * 4;
                if idx + 3 < rgba.len() {
                    rgba[idx] = cr;
                    rgba[idx + 1] = cg;
                    rgba[idx + 2] = cb;
                    rgba[idx + 3] = 255;
                }
            }
        }
    } else {
        // 단색 fill — 기존 함수 재사용
        let mut canvas2 = canvas.reborrow();
        render_outlined_glyph(
            &mut canvas2, gx, gy, bitmap, gw, gh,
            style.fill, style.outline, style.outline_r, style.alpha_thresh,
        );
    }
}

/// RGBA → PVR(ARGB1555 SquareTwiddled, type=0x01) 바이트.
///
/// PVRT 헤더(16B) + 트위들 인덱싱된 픽셀 데이터 (w×h×2B).
/// RENSA_BIG1555 등 ARGB1555 SquareTwiddled 텍스처 인코딩에 사용.
pub(crate) fn encode_pvr_argb1555_sq_twiddled(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let pixel_count = w * h;
    let data_size = pixel_count * 2;
    let pvrt_total = 8 + data_size;

    let mut buf = Vec::with_capacity(16 + data_size);
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    buf.push(0x00); // ARGB1555
    buf.push(0x01); // SquareTwiddled
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(w as u16).to_le_bytes());
    buf.extend_from_slice(&(h as u16).to_le_bytes());

    let mut pixels = vec![0u8; data_size];
    for y in 0..h {
        for x in 0..w {
            let si = (y * w + x) * 4;
            let pixel = rgba_to_argb1555(rgba[si], rgba[si + 1], rgba[si + 2], rgba[si + 3]);
            let ti = twiddle_index(x, y);
            if ti < pixel_count {
                let di = ti * 2;
                pixels[di] = pixel as u8;
                pixels[di + 1] = (pixel >> 8) as u8;
            }
        }
    }
    buf.extend_from_slice(&pixels);
    buf
}

/// RGBA → PVR(ARGB1555 Rectangle, type=0x09) 바이트.
///
/// PVRT 헤더(16B) + 픽셀 데이터 (w×h×2B).
/// OPTION.CNX 등 ARGB1555 Rectangle 텍스처 인코딩에 사용.
pub(crate) fn encode_pvr_argb1555_rect(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let pixel_count = w * h;
    let data_size = pixel_count * 2;
    let pvrt_total = 8 + data_size;

    let mut buf = Vec::with_capacity(16 + data_size);
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    buf.push(0x00); // ARGB1555
    buf.push(0x09); // Rectangle
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(w as u16).to_le_bytes());
    buf.extend_from_slice(&(h as u16).to_le_bytes());

    for i in 0..pixel_count {
        let si = i * 4;
        let pixel = rgba_to_argb1555(rgba[si], rgba[si + 1], rgba[si + 2], rgba[si + 3]);
        buf.extend_from_slice(&pixel.to_le_bytes());
    }

    buf
}

/// ARGB1555 Rectangle PVR → RGBA 바이트 배열.
pub fn decode_argb1555_rect(pvr_data: &[u8], w: usize, h: usize) -> Result<Vec<u8>, PvrError> {
    let pvrt = pvr_data.iter().position(|&b| b == b'P')
        .and_then(|p| if &pvr_data[p..p+4] == b"PVRT" { Some(p) } else { None })
        .ok_or(PvrError::NoPvrtMagic)?;
    let pixel_start = pvrt + 16;
    let pixel_count = w * h;
    let needed = pixel_start + pixel_count * 2;
    if pvr_data.len() < needed {
        return Err(PvrError::TooShort(pvr_data.len()));
    }

    let mut rgba = vec![0u8; pixel_count * 4];
    for i in 0..pixel_count {
        let off = pixel_start + i * 2;
        let val = u16::from_le_bytes([pvr_data[off], pvr_data[off + 1]]);
        let a = if val & 0x8000 != 0 { 255u8 } else { 0u8 };
        let r = (((val >> 10) & 0x1F) as u32 * 255 / 31) as u8;
        let g = (((val >> 5) & 0x1F) as u32 * 255 / 31) as u8;
        let b = ((val & 0x1F) as u32 * 255 / 31) as u8;
        let si = i * 4;
        rgba[si] = r;
        rgba[si + 1] = g;
        rgba[si + 2] = b;
        rgba[si + 3] = a;
    }
    Ok(rgba)
}

/// PNG 파일을 RGBA 바이트 배열로 로드.
pub fn load_png_rgba(path: &std::path::Path) -> Result<(Vec<u8>, u32, u32), PvrError> {
    let file = std::fs::File::open(path)
        .map_err(|e| PvrError::PngLoad(format!("{}: {}", path.display(), e)))?;
    let decoder = png::Decoder::new(file);
    let mut reader = decoder.read_info()
        .map_err(|e| PvrError::PngLoad(format!("{}: {}", path.display(), e)))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)
        .map_err(|e| PvrError::PngLoad(format!("{}: {}", path.display(), e)))?;
    let w = info.width;
    let h = info.height;

    // RGBA로 변환
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => {
            let mut out = vec![0u8; (w * h * 4) as usize];
            for i in 0..(w * h) as usize {
                out[i * 4]     = buf[i * 3];
                out[i * 4 + 1] = buf[i * 3 + 1];
                out[i * 4 + 2] = buf[i * 3 + 2];
                out[i * 4 + 3] = 255;
            }
            out
        }
        _ => return Err(PvrError::PngLoad(format!(
            "{}: 지원하지 않는 색상 타입 {:?}",
            path.display(), info.color_type
        ))),
    };
    Ok((rgba, w, h))
}

#[cfg(test)]
#[path = "pvr_tests.rs"]
mod tests;
