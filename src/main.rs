use anyhow::Result;
use clap::{Parser, Subcommand};

use dc_puyopuyon::build;
use dc_puyopuyon::cmd;

#[derive(Parser)]
#[command(name = "dc-puyopuyon", about = "뿌요뿌욘 (DC) 한글 패치 도구")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// GDI 디스크 이미지 정보 출력
    Info {
        /// GDI 파일 경로
        gdi_path: String,
    },
    /// 데이터 트랙에서 파일 추출
    Extract {
        /// GDI 파일 경로
        gdi_path: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/extract")]
        output: String,
        /// CNX 자동 해제
        #[arg(long)]
        decompress: bool,
    },
    /// 텍스트 스크립트 덤프
    Dump {
        /// 입력 디렉토리 (추출된 1ST_READ.BIN 위치)
        #[arg(short, long, default_value = "out/extract_jp")]
        input: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/scripts")]
        output: String,
        /// 파일당 최대 엔트리 수 (0 = 무제한)
        #[arg(long, default_value = "32")]
        max_entries: usize,
    },
    /// 한글 폰트 생성
    Font {
        /// TTF 폰트 파일 경로
        #[arg(default_value = "assets/fonts/NEXONLv2Gothic.ttf")]
        ttf_path: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/font")]
        output: String,
        /// 글리프 크기 (px)
        #[arg(long, default_value = "24")]
        size: f32,
        /// 윤곽선 두께 (px)
        #[arg(long, default_value = "2")]
        outline: u32,
        /// 알파 임계값 (0-255)
        #[arg(long, default_value = "32")]
        threshold: u8,
        /// 번역 디렉토리 (한글 문자 수집용)
        #[arg(long, default_value = "assets/translations")]
        translations: String,
    },
    /// 한글 패치 ROM 빌드
    Build {
        /// GDI 파일 경로
        gdi_path: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/build")]
        output: String,
        /// 번역 디렉토리
        #[arg(long, default_value = "assets/translations")]
        translations: String,
        /// 스토리 번호 (쉼표 구분, 예: "1,2,3". 비우면 전체)
        #[arg(long, default_value = "")]
        stories: String,
        /// TTF 폰트 파일 경로 (미지정 시 font_config.json의 default.font)
        #[arg(long)]
        font: Option<String>,
        /// 스토리 글리프 크기 (px, 미지정 시 font_config.json)
        #[arg(long)]
        font_size: Option<f32>,
        /// 스토리 글리프 윤곽선 (px, 미지정 시 font_config.json)
        #[arg(long)]
        glyph_outline: Option<u32>,
        /// 오프닝 자막 전용 폰트 (미지정 시 font_config.json)
        #[arg(long)]
        sub_font: Option<String>,
        /// 오프닝 자막 크기 (px, 미지정 시 font_config.json)
        #[arg(long)]
        sub_size: Option<f32>,
        /// 오프닝 자막 윤곽선 (px, 미지정 시 font_config.json)
        #[arg(long)]
        sub_outline: Option<u32>,
        /// 오프닝 자막 자간 (px, 미지정 시 font_config.json)
        #[arg(long)]
        sub_spacing: Option<f32>,
        /// 옵션 타이틀 전용 폰트 (미지정 시 font_config.json)
        #[arg(long)]
        opt_font: Option<String>,
        /// 옵션 타이틀 크기 (px, 미지정 시 font_config.json)
        #[arg(long)]
        opt_size: Option<f32>,
        /// 모드 텍스처 크기 (px, 미지정 시 font_config.json)
        #[arg(long)]
        mode_size: Option<f32>,
        /// ablation: 건너뛸 패치 (쉼표구분: routing,binary,subtitle,option_title,bonus,option_segments,ui_text)
        #[arg(long, default_value = "")]
        skip: String,
        /// 폰트 설정 JSON (기본: assets/font_config.json)
        #[arg(long, default_value = "assets/font_config.json")]
        font_config: String,
    },
    /// 1ST_READ.BIN 디스어셈블리
    Disasm {
        /// GDI 파일 경로
        gdi_path: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/disasm")]
        output: String,
        /// 재귀적 분석 (기본: 선형)
        #[arg(long)]
        recursive: bool,
        /// 어노테이션 리스팅 출력
        #[arg(long)]
        listing: bool,
        /// 요약 리포트 출력
        #[arg(long)]
        report: bool,
        /// 콜 그래프 출력
        #[arg(long)]
        callgraph: bool,
        /// 루프 감지 출력
        #[arg(long)]
        loops: bool,
        /// 상수 검색 (쉼표 구분, 예: "80,128,160")
        #[arg(long)]
        constants: Option<String>,
        /// 주소 범위 (예: "0x01CDF4..0x01D200", 파일 오프셋)
        #[arg(long)]
        range: Option<String>,
        /// 함수 주소 (자동 경계 탐지, 파일 오프셋)
        #[arg(long, name = "func")]
        func_addr: Option<String>,
    },
    /// PVR 폰트 텍스처 → PNG 변환 (글리프 추출)
    Glyph {
        /// 입력 디렉토리 (추출된 .dec 파일들)
        #[arg(short, long, default_value = "out/extract_jp")]
        input: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/glyphs")]
        output: String,
    },
    /// OCR 텍스트 → 글리프 매핑 JSON 병합
    Map {
        /// OCR 텍스트 디렉토리
        #[arg(long, default_value = "assets/ocr")]
        ocr: String,
        /// 글리프 출력 디렉토리 (_map.json 위치)
        #[arg(long, default_value = "out/glyphs/jp")]
        glyphs: String,
    },
    /// 글리프 배치 드라이런 (ROM 빌드 없이 슬롯 배치 미리보기)
    DryRun {
        /// 번역 디렉토리
        #[arg(long, default_value = "assets/translations")]
        translations: String,
        /// 스토리 번호 (쉼표 구분, 예: "1,2,3". 비우면 전체)
        #[arg(long, default_value = "")]
        stories: String,
    },
    /// xref/리터럴풀 분석 보고서
    Analyze {
        /// GDI 파일 경로
        gdi_path: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/analysis")]
        output: String,
    },
    /// 두 ROM 이미지 비교
    Diff {
        /// A ROM GDI 파일 경로
        gdi_a: String,
        /// B ROM GDI 파일 경로
        gdi_b: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/diff")]
        output: String,
        /// 상세 바이트 diff (SH-4 디스어셈블리 포함)
        #[arg(long)]
        detail: bool,
        /// 비교 대상 필터 (bin,files,content 쉼표 구분)
        #[arg(long, default_value = "")]
        filter: String,
        /// 바이트 diff 전후 컨텍스트 바이트 수
        #[arg(long, default_value = "16")]
        context: usize,
    },
    /// 대사창 맞춤 검사 (씬별 오버플로우 감지)
    CheckDialogFit {
        /// 번역 디렉토리
        #[arg(long, default_value = "assets/translations")]
        translations: String,
    },
    /// DCP 패치 생성 (Universal Dreamcast Patcher 호환)
    Patch {
        /// 원본 추출 디렉토리
        original: String,
        /// 패치된 추출 디렉토리
        patched: String,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/patch")]
        output: String,
    },
    /// 폰트 비교 이미지 생성
    FontCompare {
        /// 비교할 폰트 디렉토리
        #[arg(long, default_value = "assets/fonts")]
        fonts_dir: String,
        /// 비교할 크기 목록 (쉼표 구분)
        #[arg(long, default_value = "18,20,22,24,28")]
        sizes: String,
        /// 비교할 윤곽선 목록 (쉼표 구분)
        #[arg(long, default_value = "1,2,3")]
        outlines: String,
        /// 샘플 문자 (미지정 시 기본 세트)
        #[arg(long)]
        chars: Option<String>,
        /// 출력 디렉토리
        #[arg(short, long, default_value = "out/font_compare")]
        output: String,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Info { gdi_path } => cmd::info::cmd_info(&gdi_path),
        Commands::Extract { gdi_path, output, decompress } => {
            cmd::extract::cmd_extract(&gdi_path, &output, decompress)
        }
        Commands::Dump { input, output, max_entries } => {
            cmd::dump::cmd_dump(&input, &output, max_entries)
        }
        Commands::Font { ttf_path, output, size, outline, threshold, translations } => {
            cmd::font_gen::cmd_font(&ttf_path, &output, size, outline, threshold, &translations)
        }
        Commands::Build {
            gdi_path, output, translations, stories, font, font_size,
            glyph_outline, sub_font, sub_size, sub_outline, sub_spacing,
            opt_font, opt_size, mode_size, skip, font_config,
        } => {
            let story_nums: Vec<u32> = if stories.is_empty() {
                vec![]
            } else {
                stories.split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .collect()
            };
            build::build(&build::BuildConfig {
                gdi_path,
                output_dir: output,
                translations_dir: translations,
                stories: story_nums,
                font_path: font,
                font_size,
                glyph_outline,
                sub_font,
                sub_size,
                sub_outline,
                sub_spacing,
                opt_font,
                opt_size,
                mode_size,
                skip_patches: skip.split(',')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect(),
                font_config_path: font_config,
            })
        }
        Commands::Disasm { gdi_path, output, recursive, listing, report, callgraph, loops, constants, range, func_addr } => {
            cmd::disasm::cmd_disasm(&cmd::disasm::DisasmConfig {
                gdi_path,
                output_dir: output,
                recursive,
                listing,
                report,
                callgraph,
                loops,
                constants,
                range,
                func_addr,
            })
        }
        Commands::DryRun { translations, stories } => {
            let story_nums: Vec<u32> = if stories.is_empty() {
                vec![]
            } else {
                stories.split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .collect()
            };
            build::dry_run(&build::BuildConfig {
                gdi_path: String::new(),
                output_dir: String::new(),
                translations_dir: translations,
                stories: story_nums,
                font_path: None,
                font_size: None,
                glyph_outline: None,
                sub_font: None,
                sub_size: None,
                sub_outline: None,
                sub_spacing: None,
                opt_font: None,
                opt_size: None,
                mode_size: None,
                skip_patches: vec![],
                font_config_path: "assets/font_config.json".to_string(),
            })
        }
        Commands::Glyph { input, output } => cmd::glyph::cmd_glyph(&input, &output),
        Commands::Map { ocr, glyphs } => cmd::map::cmd_map(&ocr, &glyphs),
        Commands::Analyze { gdi_path, output } => {
            println!("분석: {} -> {}", gdi_path, output);
            anyhow::bail!("analyze 서브커맨드는 아직 구현되지 않았습니다")
        }
        Commands::Diff { gdi_a, gdi_b, output, detail, filter, context } => {
            let filters: Vec<cmd::diff::DiffFilter> = if filter.is_empty() {
                vec![]
            } else {
                let mut result = Vec::new();
                for token in filter.split(',') {
                    match token.trim() {
                        "bin" => result.push(cmd::diff::DiffFilter::Bin),
                        "files" => result.push(cmd::diff::DiffFilter::Files),
                        "content" => result.push(cmd::diff::DiffFilter::Content),
                        other => anyhow::bail!("알 수 없는 필터: '{}' (사용 가능: bin,files,content)", other),
                    }
                }
                result
            };
            cmd::diff::cmd_diff(&cmd::diff::DiffConfig {
                gdi_path_a: gdi_a,
                gdi_path_b: gdi_b,
                output_dir: output,
                detail,
                filters,
                context_bytes: context,
            })
        }
        Commands::CheckDialogFit { translations } => {
            cmd::check_dialog_fit::cmd_check_dialog_fit(&translations)
        }
        Commands::Patch { original, patched, output } => {
            cmd::patch::cmd_patch(&original, &patched, &output)
        }
        Commands::FontCompare { fonts_dir, sizes, outlines, chars, output } => {
            let sizes: Vec<f32> = sizes.split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            let outlines: Vec<u32> = outlines.split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            let custom_chars: Option<Vec<char>> = chars.as_ref()
                .map(|s| s.chars().collect());
            cmd::font_compare::run(&fonts_dir, &sizes, &outlines, custom_chars.as_deref(), &output)
        }
    }
}
