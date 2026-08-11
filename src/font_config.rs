//! 텍스처별 폰트 설정 JSON 파서.
//!
//! `assets/font_config.json`을 파싱하여 각 텍스처 빌더가
//! 독립적으로 폰트·크기·윤곽선 등을 제어할 수 있게 한다.

use anyhow::Result;
use serde::Deserialize;

// ── 기본값 함수 ──────────────────────────────────────────────

fn default_font_path() -> String {
    "assets/fonts/NEXONLv2Gothic.ttf".to_string()
}
fn default_size_24() -> f32 {
    24.0
}
fn default_size_20() -> f32 {
    20.0
}
fn default_size_22() -> f32 {
    22.0
}
fn default_size_36() -> f32 {
    36.0
}
fn default_size_44() -> f32 {
    44.0
}
fn default_size_18() -> f32 {
    18.0
}
fn default_size_14() -> f32 {
    14.0
}
fn default_size_16() -> f32 {
    16.0
}
fn default_outline_1() -> i32 {
    1
}
fn default_outline_2() -> u32 {
    2
}
fn default_outline_0() -> u32 {
    0
}
fn default_outline_3() -> u32 {
    3
}
fn default_threshold() -> u8 {
    32
}
fn default_spacing() -> f32 {
    0.0
}
fn default_fill() -> [u8; 3] {
    [220, 220, 220]
}
fn default_outline_color() -> [u8; 3] {
    [40, 40, 40]
}

// ── ResolvableFont 트레이트 ──────────────────────────────────

/// `font` 필드가 `None`이면 `FontConfigJson.default.font`로 폴백.
pub trait ResolvableFont {
    fn font(&self) -> &Option<String>;

    fn resolve_font<'a>(&'a self, config: &'a FontConfigJson) -> &'a str {
        self.font()
            .as_deref()
            .unwrap_or(&config.default.font)
    }

    /// CLI override → JSON font → default font 순으로 해결.
    fn resolve_font_with_cli<'a>(&'a self, cli: &'a Option<String>, config: &'a FontConfigJson) -> &'a str {
        cli.as_deref()
            .or_else(|| self.font().as_deref())
            .unwrap_or(&config.default.font)
    }
}

/// CLI 값(0이면 미지정) → JSON 값 순으로 해결.
#[allow(dead_code)]
pub fn resolve_f32(cli: f32, json: f32) -> f32 {
    if cli != 0.0 { cli } else { json }
}

/// CLI 값(0이면 미지정) → JSON 값 순으로 해결 (u32).
#[allow(dead_code)]
pub fn resolve_u32(cli: u32, json: u32) -> u32 {
    if cli != 0 { cli } else { json }
}

/// `ResolvableFont` 일괄 구현 매크로.
macro_rules! impl_resolvable_font {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl ResolvableFont for $ty {
                fn font(&self) -> &Option<String> {
                    &self.font
                }
            }
        )+
    };
}

// ── 최상위 구조체 ────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
pub struct FontConfigJson {
    #[serde(default)]
    pub default: DefaultFont,
    #[serde(default)]
    pub story_glyphs: StoryGlyphsConfig,
    #[serde(default)]
    pub subtitle: SubtitleConfig,
    #[serde(default)]
    pub option_title: OptionTitleConfig,
    #[serde(default)]
    pub mode_texture: ModeSizeConfig,
    #[serde(default)]
    pub ruleedit: RuleEditConfig,
    #[serde(default)]
    pub option24: SimpleFontConfig,
    #[serde(default)]
    pub sys01: SysConfig,
    #[serde(default)]
    pub sys02: SysConfig,
    #[serde(default)]
    pub rule: RuleConfig,
    #[serde(default)]
    pub calee: CaleeConfig,
    #[serde(default)]
    pub rensa_big: SimpleFontConfig,
    #[serde(default)]
    pub font_1p2p_b: SimpleFontConfig,
    #[serde(default)]
    pub sp_win: SimpleFontConfig,
    #[serde(default)]
    pub continue_texture: ContinueConfig,
    #[serde(default)]
    pub name_badge: SimpleFontConfig,
    #[serde(default)]
    pub hyaku: SimpleFontConfig,
    #[serde(default)]
    pub hyku_b: SimpleFontConfig,
    /// FONTNAZO / FONTDRAW / MODE_KAN UI 글리프 텍스처
    #[serde(default)]
    pub ui_glyphs: SimpleFontConfig,
}

impl FontConfigJson {
    /// JSON 문자열에서 파싱.
    pub fn parse(s: &str) -> Result<Self> {
        let config: Self = serde_json::from_str(s)
            .map_err(|e| anyhow::anyhow!("font_config JSON 파싱 실패: {e}"))?;
        Ok(config)
    }

    /// 파일 경로에서 로드.
    pub fn load(path: &str) -> Result<Self> {
        let s = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("font_config 파일 읽기 실패 ({path}): {e}"))?;
        Self::parse(&s)
    }

    /// 기본 폰트 경로 단축 접근.
    pub fn default_font(&self) -> &str {
        &self.default.font
    }

    /// 섹션 이름으로 해당 섹션의 font 경로를 해결.
    /// font=null이면 default font 경로 반환. font 키가 없는 섹션도 default 반환.
    pub fn resolve_section_font(&self, section: &str) -> Option<String> {
        let font_opt: Option<&Option<String>> = match section {
            "sys01" => Some(&self.sys01.font),
            "sys02" => Some(&self.sys02.font),
            "rensa_big" => Some(&self.rensa_big.font),
            "font_1p2p_b" => Some(&self.font_1p2p_b.font),
            "sp_win" => Some(&self.sp_win.font),
            "continue_texture" => Some(&self.continue_texture.font),
            "name_badge" => Some(&self.name_badge.font),
            "hyaku" => Some(&self.hyaku.font),
            "hyku_b" => Some(&self.hyku_b.font),
            "rule" => Some(&self.rule.font),
            "calee" => Some(&self.calee.font),
            "ruleedit" => Some(&self.ruleedit.font),
            "option24" => Some(&self.option24.font),
            _ => None,
        };
        match font_opt {
            Some(Some(path)) => Some(path.clone()),
            _ => Some(self.default.font.clone()),
        }
    }
}

// ── 개별 설정 구조체 ─────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct DefaultFont {
    #[serde(default = "default_font_path")]
    pub font: String,
}

impl Default for DefaultFont {
    fn default() -> Self {
        Self {
            font: default_font_path(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct StoryGlyphsConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_24")]
    pub size: f32,
    #[serde(default = "default_outline_2")]
    pub outline: u32,
    #[serde(default = "default_threshold")]
    pub threshold: u8,
}

impl Default for StoryGlyphsConfig {
    fn default() -> Self {
        Self {
            font: None,
            size: default_size_24(),
            outline: default_outline_2(),
            threshold: default_threshold(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SubtitleConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_20")]
    pub size: f32,
    #[serde(default = "default_outline_0")]
    pub outline: u32,
    #[serde(default = "default_spacing")]
    pub spacing: f32,
}

impl Default for SubtitleConfig {
    fn default() -> Self {
        Self {
            font: None,
            size: default_size_20(),
            outline: default_outline_0(),
            spacing: default_spacing(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct OptionTitleConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_36")]
    pub size: f32,
}

impl Default for OptionTitleConfig {
    fn default() -> Self {
        Self {
            font: None,
            size: default_size_36(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ModeSizeConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_22")]
    pub size: f32,
}

impl Default for ModeSizeConfig {
    fn default() -> Self {
        Self {
            font: None,
            size: default_size_22(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct RuleEditConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_18")]
    pub size: f32,
    #[serde(default = "default_row_height_24")]
    pub row_height: usize,
    #[serde(default = "default_row_count_10")]
    pub row_count: usize,
}

impl Default for RuleEditConfig {
    fn default() -> Self {
        Self { font: None, size: default_size_18(), row_height: 24, row_count: 10 }
    }
}

fn default_row_height_24() -> usize { 24 }
fn default_row_count_10() -> usize { 10 }

#[derive(Debug, Deserialize)]
pub struct SysConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_44")]
    pub title_size: f32,
    #[serde(default = "default_size_18")]
    pub label_size: f32,
    #[serde(default = "default_size_14")]
    pub small_size: f32,
    #[serde(default = "default_size_20")]
    pub large_size: f32,
    #[serde(default = "default_size_16")]
    pub sub_label_size: f32,
    #[serde(default = "default_outline_1")]
    pub outline: i32,
    /// `sys02`가 `"inherit": "sys01"`을 지정하면 파싱 시 무시하되 보존.
    #[serde(default)]
    #[allow(dead_code)]
    pub inherit: Option<String>,
}

impl Default for SysConfig {
    fn default() -> Self {
        Self {
            font: None,
            title_size: default_size_44(),
            label_size: default_size_18(),
            small_size: default_size_14(),
            large_size: default_size_20(),
            sub_label_size: default_size_16(),
            outline: default_outline_1(),
            inherit: None,
        }
    }
}

fn default_size_28() -> f32 {
    28.0
}

#[derive(Debug, Deserialize)]
pub struct RuleConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_36")]
    pub title_size: f32,
    #[serde(default = "default_size_28")]
    pub sub_title_size: f32,
    #[serde(default = "default_size_20")]
    pub body_size: f32,
    #[serde(default = "default_outline_3")]
    pub outline: u32,
}

impl Default for RuleConfig {
    fn default() -> Self {
        Self {
            font: None,
            title_size: default_size_36(),
            sub_title_size: default_size_28(),
            body_size: default_size_20(),
            outline: default_outline_3(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CaleeConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_28")]
    pub label_size: f32,
    #[serde(default = "default_size_22")]
    pub sub_label_size: f32,
    #[serde(default = "default_outline_2")]
    pub outline: u32,
}

impl Default for CaleeConfig {
    fn default() -> Self {
        Self {
            font: None,
            label_size: default_size_28(),
            sub_label_size: default_size_22(),
            outline: default_outline_2(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SimpleFontConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_24")]
    pub size: f32,
    #[serde(default = "default_outline_2")]
    pub outline: u32,
    #[serde(default)]
    pub spacing: i32,
}

impl Default for SimpleFontConfig {
    fn default() -> Self {
        Self {
            font: None,
            size: default_size_24(),
            outline: default_outline_2(),
            spacing: 0,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ContinueConfig {
    pub font: Option<String>,
    #[serde(default = "default_size_24")]
    pub cell_size: f32,
    #[serde(default = "default_size_24")]
    #[allow(dead_code)]
    pub outer_size: f32,
    #[serde(default = "default_fill")]
    pub fill: [u8; 3],
    #[serde(default = "default_outline_color")]
    pub outline_color: [u8; 3],
}

impl Default for ContinueConfig {
    fn default() -> Self {
        Self {
            font: None,
            cell_size: default_size_24(),
            outer_size: default_size_24(),
            fill: default_fill(),
            outline_color: default_outline_color(),
        }
    }
}

// ── ResolvableFont 일괄 구현 ─────────────────────────────────

impl_resolvable_font!(
    StoryGlyphsConfig,
    SubtitleConfig,
    OptionTitleConfig,
    ModeSizeConfig,
    RuleEditConfig,
    SysConfig,
    RuleConfig,
    CaleeConfig,
    SimpleFontConfig,
    ContinueConfig,
);

// ── 테스트 ───────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_default_config() {
        // 최소 JSON — default만 지정, 나머지는 serde default 활용
        let json = r#"{ "default": { "font": "test.ttf" } }"#;
        let cfg = FontConfigJson::parse(json).unwrap();

        assert_eq!(cfg.default_font(), "test.ttf");
        assert_eq!(cfg.story_glyphs.size, 24.0);
        assert_eq!(cfg.story_glyphs.outline, 2);
        assert_eq!(cfg.story_glyphs.threshold, 32);
        assert_eq!(cfg.subtitle.size, 20.0);
        assert_eq!(cfg.subtitle.outline, 0);
        assert_eq!(cfg.subtitle.spacing, 0.0);
        assert_eq!(cfg.option_title.size, 36.0);
        assert_eq!(cfg.mode_texture.size, 22.0);
        assert_eq!(cfg.sys01.title_size, 44.0);
        assert_eq!(cfg.sys01.label_size, 18.0);
        assert_eq!(cfg.sys01.outline, 1);
        assert_eq!(cfg.continue_texture.fill, [220, 220, 220]);
        assert_eq!(cfg.continue_texture.outline_color, [40, 40, 40]);
    }

    #[test]
    fn test_font_fallback() {
        // font가 null → default 폴백
        let json = r#"{
            "default": { "font": "fallback.ttf" },
            "story_glyphs": { "font": null, "size": 30 },
            "subtitle": { "font": "custom_sub.ttf" }
        }"#;
        let cfg = FontConfigJson::parse(json).unwrap();

        // null → fallback
        assert!(cfg.story_glyphs.font.is_none());
        assert_eq!(cfg.story_glyphs.resolve_font(&cfg), "fallback.ttf");
        assert_eq!(cfg.story_glyphs.size, 30.0);

        // 명시적 폰트 → 그 폰트
        assert_eq!(
            cfg.subtitle.font.as_deref(),
            Some("custom_sub.ttf")
        );
        assert_eq!(cfg.subtitle.resolve_font(&cfg), "custom_sub.ttf");
    }

    #[test]
    fn test_full_config_parse() {
        // 실제 assets/font_config.json 구조와 동일한 전체 JSON 파싱
        let json = r#"{
            "default": { "font": "assets/fonts/NEXONLv2Gothic.ttf" },
            "story_glyphs": { "font": null, "size": 24, "outline": 2, "threshold": 32 },
            "subtitle": { "font": null, "size": 20, "outline": 0, "spacing": 0 },
            "option_title": { "font": null, "size": 36 },
            "mode_texture": { "font": null, "size": 22 },
            "sys01": { "font": null, "title_size": 44, "label_size": 18, "small_size": 14, "large_size": 20, "sub_label_size": 16, "outline": 1 },
            "sys02": { "font": null, "inherit": "sys01" },
            "calee": { "font": null, "label_size": 28, "sub_label_size": 22, "outline": 2 },
            "rensa_big": { "font": null, "size": 24, "outline": 2 },
            "font_1p2p_b": { "font": null, "size": 28, "outline": 2 },
            "sp_win": { "font": null, "size": 28, "outline": 2 },
            "continue_texture": { "font": null, "cell_size": 24, "outer_size": 24, "fill": [220,220,220], "outline_color": [40,40,40] },
            "name_badge": { "font": null, "size": 28, "outline": 2 }
        }"#;
        let cfg = FontConfigJson::parse(json).unwrap();

        assert_eq!(cfg.calee.label_size, 28.0);
        assert_eq!(cfg.calee.sub_label_size, 22.0);
        assert_eq!(cfg.calee.outline, 2);
        assert_eq!(cfg.font_1p2p_b.size, 28.0);
        assert_eq!(cfg.sp_win.size, 28.0);
        assert_eq!(cfg.name_badge.size, 28.0);
        assert_eq!(cfg.sys02.inherit.as_deref(), Some("sys01"));
        assert_eq!(cfg.continue_texture.cell_size, 24.0);
    }

    #[test]
    fn test_empty_json() {
        // 완전히 빈 JSON — 모든 필드가 기본값
        let cfg = FontConfigJson::parse("{}").unwrap();
        assert_eq!(cfg.default_font(), "assets/fonts/NEXONLv2Gothic.ttf");
        assert_eq!(cfg.story_glyphs.size, 24.0);
        assert!(cfg.story_glyphs.font.is_none());
        assert_eq!(
            cfg.story_glyphs.resolve_font(&cfg),
            "assets/fonts/NEXONLv2Gothic.ttf"
        );
    }
}
