use super::*;

// ── nearest_palette_index 회귀 테스트 ──

#[test]
fn test_nearest_palette_index_transparent_returns_zero() {
    let mut palette: Palette256 = [(0, 0, 0, 0); 256];
    palette[1] = (255, 255, 255, 255);
    // 투명 픽셀(a < 128) → 항상 인덱스 0
    assert_eq!(nearest_palette_index(255, 255, 255, 0, &palette), 0);
    assert_eq!(nearest_palette_index(255, 255, 255, 127, &palette), 0);
}

#[test]
fn test_nearest_palette_index_exact_match() {
    let mut palette: Palette256 = [(0, 0, 0, 0); 256];
    palette[48] = (213, 213, 213, 255);
    palette[1] = (213, 213, 213, 255);
    // 동일 색상이 여러 인덱스에 있으면 가장 낮은 인덱스 반환
    assert_eq!(nearest_palette_index(213, 213, 213, 255, &palette), 1);
}

#[test]
fn test_nearest_palette_index_closest_match() {
    let mut palette: Palette256 = [(0, 0, 0, 0); 256];
    palette[10] = (100, 0, 0, 255);
    palette[20] = (200, 0, 0, 255);
    // (190,0,0)은 (200,0,0)에 더 가까움
    assert_eq!(nearest_palette_index(190, 0, 0, 255, &palette), 20);
}

// ── encode_pvr_pal8_twiddled roundtrip 테스트 ──

#[test]
fn test_encode_pal8_twiddled_roundtrip() {
    let w = 8usize;
    let h = 8usize;
    // 단색(인덱스 5) RGBA 이미지
    let mut palette: Palette256 = [(0, 0, 0, 0); 256];
    palette[5] = (128, 64, 32, 255);
    let (r, g, b, a) = palette[5];
    let rgba: Vec<u8> = (0..w * h).flat_map(|_| [r, g, b, a]).collect();

    let pvr_bytes = encode_pvr_pal8_twiddled(&rgba, w, h, &palette);

    // PVRT 헤더 (GBIX 없음)
    assert_eq!(&pvr_bytes[0..4], b"PVRT");
    // pixel_format=0x00 (ARGB1555 팔레트), texture_type=0x07 (Pal8bppTwiddled)
    assert_eq!(pvr_bytes[8], 0x00);
    assert_eq!(pvr_bytes[9], 0x07);
    // width/height
    let pw = u16::from_le_bytes([pvr_bytes[12], pvr_bytes[13]]);
    let ph = u16::from_le_bytes([pvr_bytes[14], pvr_bytes[15]]);
    assert_eq!(pw, w as u16);
    assert_eq!(ph, h as u16);
    // 픽셀 데이터: 모든 바이트가 인덱스 5여야 함
    let pixel_start = 16;
    let pixel_data = &pvr_bytes[pixel_start..pixel_start + w * h];
    for (i, &byte) in pixel_data.iter().enumerate() {
        assert_eq!(byte, 5, "pixel[{i}] 인덱스가 5여야 함, 실제: {byte}");
    }
}

#[test]
fn test_twiddle_index() {
    // (0,0) → 0, (1,0) → 2, (0,1) → 1, (1,1) → 3
    assert_eq!(twiddle_index(0, 0), 0);
    assert_eq!(twiddle_index(1, 0), 2);
    assert_eq!(twiddle_index(0, 1), 1);
    assert_eq!(twiddle_index(1, 1), 3);
}

#[test]
fn test_argb1555() {
    // 흰색 불투명: 1_11111_11111_11111 = 0xFFFF
    let (r, g, b, a) = argb1555_to_rgba(0xFFFF);
    assert_eq!((r, g, b, a), (255, 255, 255, 255));
    // 검정 투명: 0x0000
    let (r, g, b, a) = argb1555_to_rgba(0x0000);
    assert_eq!((r, g, b, a), (0, 0, 0, 0));
}

#[test]
fn test_argb4444() {
    let (r, g, b, a) = argb4444_to_rgba(0xFFFF);
    assert_eq!((r, g, b, a), (255, 255, 255, 255));
}

#[test]
fn test_encode_argb4444_rect_red_pixel() {
    // 빨강 불투명: R=255, G=0, B=0, A=255
    let rgba = [255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 255, 255, 255, 255];
    let pvr = encode_pvr_argb4444_rect(&rgba, 2, 2);
    // GBIX(16) + PVRT(16) + 4 pixels × 2 bytes = 40
    assert_eq!(pvr.len(), 16 + 16 + 8);
    // GBIX 헤더
    assert_eq!(&pvr[0..4], b"GBIX");
    // PVRT 헤더
    assert_eq!(&pvr[16..20], b"PVRT");
    // pixel_format=0x02 (ARGB4444), texture_type=0x09 (Rectangle)
    assert_eq!(pvr[24], 0x02);
    assert_eq!(pvr[25], 0x09);
    // 첫 픽셀: A=F, R=F, G=0, B=0 → 0xFF00
    let pixel0 = u16::from_le_bytes([pvr[32], pvr[33]]);
    assert_eq!(pixel0, 0xFF00, "빨강 불투명 ARGB4444 인코딩 실패");
    // 두 번째 픽셀: A=8, R=0, G=F, B=0 → 0x80F0
    let pixel1 = u16::from_le_bytes([pvr[34], pvr[35]]);
    assert_eq!(pixel1, 0x80F0, "초록 반투명 ARGB4444 인코딩 실패");
    // 세 번째 픽셀: A=0, R=0, G=0, B=F → 0x000F
    let pixel2 = u16::from_le_bytes([pvr[36], pvr[37]]);
    assert_eq!(pixel2, 0x000F, "파랑 투명 ARGB4444 인코딩 실패");
    // 네 번째 픽셀: A=F, R=F, G=F, B=F → 0xFFFF
    let pixel3 = u16::from_le_bytes([pvr[38], pvr[39]]);
    assert_eq!(pixel3, 0xFFFF, "흰색 불투명 ARGB4444 인코딩 실패");
}

#[test]
fn test_encode_argb1555_sq_twiddled_roundtrip() {
    // 8×8 체커보드 패턴으로 라운드트립 검증
    let w = 8usize;
    let h = 8usize;
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let si = (y * w + x) * 4;
            if (x + y) % 2 == 0 {
                rgba[si] = 255; rgba[si+1] = 255; rgba[si+2] = 255; rgba[si+3] = 255; // 흰색
            } else {
                rgba[si] = 0; rgba[si+1] = 0; rgba[si+2] = 0; rgba[si+3] = 255; // 검정
            }
        }
    }
    let pvr_bytes = encode_pvr_argb1555_sq_twiddled(&rgba, w, h);
    assert_eq!(&pvr_bytes[0..4], b"PVRT");
    assert_eq!(pvr_bytes[8], 0x00); // ARGB1555
    assert_eq!(pvr_bytes[9], 0x01); // SquareTwiddled

    // 디코딩하여 원본과 비교 (ARGB1555 양자화 → 3비트 손실 있으므로 threshold 비교)
    let tex = PvrTexture::parse(&pvr_bytes).unwrap();
    let decoded = tex.decode_rgba().unwrap();
    for y in 0..h {
        for x in 0..w {
            let si = (y * w + x) * 4;
            let orig_white = rgba[si] > 128;
            let dec_white = decoded[si] > 128;
            assert_eq!(orig_white, dec_white,
                "pixel ({x},{y}): orig_white={orig_white}, dec_white={dec_white}");
        }
    }
}

#[test]
fn test_encode_argb4444_rect_roundtrip() {
    // 인코더→디코더 왕복 검증 (4비트 양자화 고려)
    let rgba = [0xF0, 0x80, 0x30, 0xA0]; // 양자화: F,8,3,A
    let pvr = encode_pvr_argb4444_rect(&rgba, 1, 1);
    let pixel = u16::from_le_bytes([pvr[32], pvr[33]]);
    let (r, g, b, a) = argb4444_to_rgba(pixel);
    assert_eq!(r >> 4, 0xF);
    assert_eq!(g >> 4, 0x8);
    assert_eq!(b >> 4, 0x3);
    assert_eq!(a >> 4, 0xA);
}

#[test]
fn test_encode_argb4444_rect_dimensions() {
    // 512×512 크기 검증
    let rgba = vec![0u8; 512 * 512 * 4];
    let pvr = encode_pvr_argb4444_rect(&rgba, 512, 512);
    // width/height 필드 확인
    let w = u16::from_le_bytes([pvr[28], pvr[29]]);
    let h = u16::from_le_bytes([pvr[30], pvr[31]]);
    assert_eq!(w, 512);
    assert_eq!(h, 512);
    // 전체 크기: GBIX(16) + PVRT(16) + 512*512*2
    assert_eq!(pvr.len(), 16 + 16 + 512 * 512 * 2);
}
