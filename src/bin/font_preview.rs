//! 후보 폰트 비교 렌더링 도구.
//!
//! 각 TTF 폰트를 게임의 32×32 ARGB1555 스타일로 렌더링하여
//! 사이즈별 비교 시트 PNG를 생성한다.
//!
//! 사용법: cargo run --bin font_preview -- [--fonts-dir <path>] [-o <output>]

use std::path::{Path, PathBuf};
use dc_puyopuyon::font::{render_glyph_cell, FontConfig};

const CELL: u32 = 32;

/// 비교할 폰트 사이즈 목록
const SIZES: &[f32] = &[20.0, 22.0, 24.0, 26.0];

/// 사이즈별로 보여줄 샘플 문자 (한 행 분량)
const SAMPLE_LINE: &[char] = &[
    '뿌', '요', '욘', '한', '글', '패', '치', '대',
];

/// 2줄차 — 복잡한 자모/받침
const SAMPLE_LINE2: &[char] = &[
    '읽', '없', '짧', '겹', '흙', '뿐', '쪽', '형',
];

/// 사이즈 블록 간 간격
const BLOCK_GAP: u32 = 12;
/// 라벨 영역 왼쪽 너비
const LABEL_WIDTH: u32 = 160;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    let fonts_dir = arg_value(&args, "--fonts-dir")
        .unwrap_or_else(|| "../fonts".to_string());
    let output_dir = arg_value(&args, "-o")
        .unwrap_or_else(|| "out/font_preview".to_string());

    std::fs::create_dir_all(&output_dir)?;

    let fonts = collect_fonts(Path::new(&fonts_dir))?;
    println!("폰트 {}개 발견\n", fonts.len());

    // 가로 배열: [라벨] [20px 글리프] [22px] [24px] [26px]
    let chars_per_block = SAMPLE_LINE.len().max(SAMPLE_LINE2.len()) as u32;
    let block_w = chars_per_block * CELL;
    let img_width = LABEL_WIDTH + SIZES.len() as u32 * block_w
        + (SIZES.len() as u32 - 1) * BLOCK_GAP;

    // 레이아웃: 폰트당 사이즈라벨(12) + 2행 글리프(64) + 구분선(6) = 82
    let size_label_h = 12u32;
    let glyph_rows = 2u32;
    let section_h = size_label_h + glyph_rows * CELL + 6;
    let total_height = section_h * fonts.len() as u32;

    let mut img = vec![0u8; (img_width * total_height * 4) as usize];
    fill_bg(&mut img, img_width, total_height, 35);

    let mut y = 0u32;
    let mut ok_count = 0;

    for (font_name, font_path) in &fonts {
        print!("  {} ... ", font_name);

        let font_data = match std::fs::read(font_path) {
            Ok(d) => d,
            Err(e) => { println!("읽기 실패: {}", e); y += section_h; continue; }
        };
        let font = match fontdue::Font::from_bytes(
            font_data.as_slice(), fontdue::FontSettings::default()
        ) {
            Ok(f) => f,
            Err(e) => { println!("로드 실패: {}", e); y += section_h; continue; }
        };

        // 왼쪽: 폰트 이름 라벨
        draw_label(&mut img, img_width, 4, y + size_label_h + 12, font_name, [255, 200, 0]);

        // 각 사이즈를 가로로 나열
        for (si, &size) in SIZES.iter().enumerate() {
            let bx = LABEL_WIDTH + si as u32 * (block_w + BLOCK_GAP);

            // 사이즈 라벨
            let size_text = format!("{}px", size as u32);
            draw_label(&mut img, img_width, bx, y + 2, &size_text, [160, 160, 160]);

            let config = FontConfig {
                font_size: size,
                outline_px: 2,
                cell_size: CELL,
                alpha_threshold: 32,
            };

            let gy = y + size_label_h;

            // 1줄: 기본 문자
            for (i, &ch) in SAMPLE_LINE.iter().enumerate() {
                let cell = render_glyph_cell(&font, ch, &config);
                blit_cell(&mut img, img_width, bx + i as u32 * CELL, gy, &cell);
            }

            // 2줄: 복잡한 문자
            for (i, &ch) in SAMPLE_LINE2.iter().enumerate() {
                let cell = render_glyph_cell(&font, ch, &config);
                blit_cell(&mut img, img_width, bx + i as u32 * CELL, gy + CELL, &cell);
            }
        }

        // 구분선
        let line_y = y + section_h - 2;
        for x in 0..img_width {
            let idx = ((line_y * img_width + x) * 4) as usize;
            if idx + 3 < img.len() {
                img[idx] = 60; img[idx+1] = 60; img[idx+2] = 60; img[idx+3] = 255;
            }
        }

        y += section_h;
        ok_count += 1;
        println!("OK");
    }

    let master_path = format!("{}/comparison.png", output_dir);
    save_rgba_png(&img, img_width, total_height, Path::new(&master_path))?;
    println!("\n비교 시트 ({} 폰트 × {} 사이즈) → {}", ok_count, SIZES.len(), master_path);

    Ok(())
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1).cloned())
}

// ── 폰트 수집 ──────────────────────────────────────────

fn collect_fonts(dir: &Path) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let preferred: &[(&str, &str)] = &[
        ("BMJUA", "BMJUA.ttf"),
        ("Maplestory_Bold", "Maplestory Bold.ttf"),
        ("Maplestory_Light", "Maplestory Light.ttf"),
        ("Bazzi", "Bazzi.ttf"),
        ("Jalnan2", "Jalnan2TTF.ttf"),
        ("JalnanGothic", "JalnanGothicTTF.ttf"),
        ("Mulmaru", "Mulmaru.ttf"),
        ("MulmaruMono", "MulmaruMono.ttf"),
        ("Mabinogi", "Mabinogi_Classic_TTF.ttf"),
        ("Lv1Gothic_Regular", "NEXONLv1GothicRegular.ttf"),
        ("Lv1Gothic_Bold", "NEXONLv1GothicBold.ttf"),
        ("Lv2Gothic_Regular", "NEXON Lv2 Gothic.ttf"),
        ("Lv2Gothic_Medium", "NEXON Lv2 Gothic Medium.ttf"),
        ("Warhaven_Regular", "NEXON_Warhaven_Regular.ttf"),
        ("ForgedBlade_Light", "DNFForgedBlade-Light.ttf"),
        ("ForgedBlade_Medium", "DNFForgedBlade-Medium.ttf"),
        ("ONE_Mobile_POP", "ONE Mobile POP.ttf"),
        ("Football_Gothic_L", "NEXON Football Gothic L.otf"),
        ("DNF_BitBit", "DNFBitBitv2.ttf"),
        ("Galmuri11", "Galmuri11.ttf"),
        ("Galmuri14", "Galmuri14.ttf"),
        ("neodgm", "neodgm.ttf"),
        ("NeoDGM_Pro", "NeoDunggeunmoPro-Regular.ttf"),
        ("dalmoori", "dalmoori.ttf"),
        ("ArkPixel16", "ark-pixel-16px-proportional-ko.ttf"),
    ];

    let mut fonts = Vec::new();
    for (name, filename) in preferred {
        if let Some(path) = find_file_recursive(dir, filename) {
            fonts.push((name.to_string(), path));
        }
    }

    Ok(fonts)
}

fn find_file_recursive(dir: &Path, target: &str) -> Option<PathBuf> {
    let target_lower = target.to_lowercase();
    for entry in walkdir(dir) {
        if let Some(fname) = entry.file_name().and_then(|f| f.to_str())
            && (fname.to_lowercase() == target_lower
                || fname == target)
        {
            return Some(entry);
        }
    }
    None
}

fn walkdir(dir: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                result.extend(walkdir(&path));
            } else {
                result.push(path);
            }
        }
    }
    result
}

// ── 그리기 ──────────────────────────────────────────────

fn fill_bg(img: &mut [u8], w: u32, h: u32, gray: u8) {
    for i in 0..(w * h) as usize {
        img[i * 4] = gray;
        img[i * 4 + 1] = gray;
        img[i * 4 + 2] = gray;
        img[i * 4 + 3] = 255;
    }
}

fn blit_cell(dst: &mut [u8], dst_width: u32, dx: u32, dy: u32, cell: &[u8]) {
    for y in 0..CELL {
        for x in 0..CELL {
            let src_idx = ((y * CELL + x) * 4) as usize;
            let a = cell[src_idx + 3];
            if a > 0 {
                let dst_idx = (((dy + y) * dst_width + dx + x) * 4) as usize;
                if dst_idx + 3 < dst.len() {
                    let sa = a as u32;
                    let da = 255 - sa;
                    dst[dst_idx] = ((cell[src_idx] as u32 * sa + dst[dst_idx] as u32 * da) / 255) as u8;
                    dst[dst_idx + 1] = ((cell[src_idx + 1] as u32 * sa + dst[dst_idx + 1] as u32 * da) / 255) as u8;
                    dst[dst_idx + 2] = ((cell[src_idx + 2] as u32 * sa + dst[dst_idx + 2] as u32 * da) / 255) as u8;
                    dst[dst_idx + 3] = 255;
                }
            }
        }
    }
}

fn draw_label(img: &mut [u8], width: u32, x: u32, y: u32, text: &str, color: [u8; 3]) {
    let mut cx = x;
    for ch in text.chars() {
        if let Some(glyph) = bitmap_char(ch) {
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..5u32 {
                    if bits & (1 << (4 - col)) != 0 {
                        let px = cx + col;
                        let py = y + row as u32;
                        if px < width {
                            let idx = ((py * width + px) * 4) as usize;
                            if idx + 3 < img.len() {
                                img[idx] = color[0];
                                img[idx + 1] = color[1];
                                img[idx + 2] = color[2];
                                img[idx + 3] = 255;
                            }
                        }
                    }
                }
            }
            cx += 6;
        } else {
            cx += 4;
        }
    }
}

fn bitmap_char(ch: char) -> Option<[u8; 7]> {
    Some(match ch {
        'A' | 'a' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' | 'b' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' | 'c' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' | 'd' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' | 'e' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' | 'f' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' | 'g' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' | 'h' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' | 'i' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' | 'j' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' | 'k' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' | 'l' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' | 'm' => [0b10001, 0b11011, 0b10101, 0b10001, 0b10001, 0b10001, 0b10001],
        'N' | 'n' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' | 'o' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' | 'p' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'R' | 'r' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' | 's' => [0b01110, 0b10001, 0b10000, 0b01110, 0b00001, 0b10001, 0b01110],
        'T' | 't' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' | 'u' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' | 'v' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' | 'w' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' | 'x' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' | 'y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' | 'z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        'Q' | 'q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b01110, 0b00011],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10001, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b10001, 0b01110],
        ' ' => [0; 7],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100],
        ':' => [0b00000, 0b00100, 0b00000, 0b00000, 0b00000, 0b00100, 0b00000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        _ => return None,
    })
}

// ── PNG 출력 ───────────────────────────────────────────

fn save_rgba_png(data: &[u8], width: u32, height: u32, path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(path)?;
    let w = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(data)?;
    Ok(())
}
