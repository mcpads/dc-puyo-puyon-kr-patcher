# dc-puyopuyon-kr-patcher

드림캐스트 **뿌요뿌욘** (ぷよぷよ~ん / Puyo Puyo 4, 1999, Sega) 한글 패치 코드베이스.

JP ROM (GDI)에서 텍스트를 추출하고, 한글 폰트/텍스트를 삽입해 패치된 ROM 및 DCP 패치를 생성하는 Rust CLI 도구입니다.

> 패치 파일 다운로드 및 적용 방법은 [뿌요뿌요 시리즈 한글 번역 프로젝트](https://github.com/mcpads/puyo-puyo-kr-patch)를 참조하세요.

> 자매 프로젝트: [ss-madou-kr-patch](https://github.com/mcpads/ss-madou-kr-patch) | [sfc-madou-kr-patch](https://github.com/mcpads/sfc-madou-kr-patch) | [md-madou-kr-patch](https://github.com/mcpads/md-madou-kr-patch)

## 빌드

```bash
cargo build
cargo test
```

## 사용법

```bash
# ROM 정보 출력
cargo run --bin dc-puyopuyon -- info <gdi_path>

# 파일 추출
cargo run --bin dc-puyopuyon -- extract <gdi_path>

# 텍스트 덤프
cargo run --bin dc-puyopuyon -- dump

# 한글 패치 ROM 빌드
cargo run --bin dc-puyopuyon -- build <gdi_path>

# DCP 패치 생성
cargo run --bin dc-puyopuyon -- patch <원본_추출> <패치_추출>

# SH-4 디스어셈블리
cargo run --bin dc-puyopuyon -- disasm <gdi_path>
```

에셋(폰트, 번역 JSON, 텍스처)과 ROM 파일은 포함되지 않습니다.

## 아키텍처

### 빌드 파이프라인
1. 번역 JSON 로드 + 한글 문자 수집
2. 한글 폰트 아틀라스 생성 (TTF -> PVR)
3. GDI 파싱 + ISO9660 파일 목록 수집
4. 스토리 텍스트 relocation (3단계 포인터 전체 재배치)
5. 라우팅 테이블 확장 (332 -> 508 슬롯)
6. 바이너리 패치 (KANJI height + 데이터 블록 포인터)
7. 오프닝 자막 베이킹
8. 오프닝 자막 시스템 빌드 (CaveBuilder + SH-4 코드 생성)
9. OPTION 타이틀 + 보너스 라벨 + CONTINUE sprite 패치
10. UI 텍스트 한글화 (FONTNAZO/FONTDRAW/MODE_KAN)
11. 1ST_READ.BIN 디스크 기록
12. 텍스처 교체 파이프라인
13. EDC/ECC 재생성

### 주요 모듈
- `addr.rs` — DcAddr/FileOffset newtype (타입 안전 주소 변환)
- `build.rs` — 한글 패치 ROM 빌드 오케스트레이터
- `story.rs` — 스토리 relocation (서브테이블 보존 + 4-phase gap packing)
- `texture_pipeline.rs` — Phase 6 텍스처 교체/베이킹
- `pvr.rs` — PVR 텍스처 파서 + RgbaCanvas
- `sh4/` — SH-4 CPU 디코더/인코더/미니 어셈블러
- `subtitle/` — 오프닝 자막 엔티티 시스템 (CaveBuilder + SH-4 코드 생성)
- `disc/` — GDI/ISO9660/EDC·ECC 디스크 이미지 처리
- `disasm/` — SH-4 디스어셈블리 엔진

## 크레딧

- **패치 제작자**: mcpads
- **리버싱**: mcpads (with Claude Code)
- **한글 번역**: Claude Code (Opus 4.6) 및 Codex (GPT 5.4)
- **QA**: mcpads
- **원작**: Sega / Compile (1999)

## 라이선스

본 코드는 개인적, 비상업적 용도로 제공됩니다. 원작 게임의 저작권은 해당 권리자에게 있습니다.
