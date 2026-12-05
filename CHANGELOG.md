# Changelog

Tất cả thay đổi đáng chú ý của dự án **Agentic Computer** sẽ được ghi nhận tại đây.

Định dạng tuân theo [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) và Semantic Versioning.

## [Unreleased] — Hướng tới `v0.2.0` (Windows 11 Desktop App & Shared Engine)

### Added
- **Shared Rust Engine (`crates/engine` — `agentic-engine`):** Tách toàn bộ nghiệp vụ dùng chung (hoàn toàn UI-agnostic) cho CLI và Desktop App:
  - `timestamp`: Định dạng UTC RFC 3339 không phụ thuộc crate ngoài.
  - `journal`: Sổ chống gửi trùng bền đĩa bổ sung `reconcile(id)` (kiểm tra chặt SHA-256 hex) và sự kiện audit `JOURNAL_RECONCILED`.
  - `library`: `WorkflowLibrary` hỗ trợ `load`, `rename` (metadata sidecar `metadata.json` atomic, giữ nguyên schema v1/v2), `delete`, và nạp hợp nhất Workflow v1/v2.
  - `audit`: `RunSession` ghi `timestamp` RFC 3339 trên mọi dòng JSONL, `duration_ms`, `input_tokens`/`output_tokens`, và `WorkflowOutput` dùng chung.
- **Planner hợp nhất (`crates/planner`):** Chuẩn hóa trait `LlmPlanner` & `ConfiguredPlanner`, bổ sung `OpenAiPlanner::prepare_web()`, trích xuất `TokenUsage` cho cả OpenAI và `llama.cpp`.
- **CLI Parity (`crates/cli`):** Lệnh `replay` hỗ trợ cả Workflow v1 lẫn Workflow v2 (`--allow-local-form`, `--journal-dir`) và dùng chung `Journal` chống gửi trùng.
- **Form Web v2.1 (`crates/core`, `crates/browser-cdp`):** Hỗ trợ trang nhiều `<form method="post">` (lưu `form_id` + `action`), thêm kiểu trường `checkbox` và `radio` (tối đa 20 trường), hỗ trợ quy tắc xác nhận `contains` tương thích ngược hoàn toàn với file Workflow v2 cũ.
- **Desktop App Windows 11 (`apps/desktop` — Tauri v2):** Khởi tạo ứng dụng Desktop Windows 11 (ADR-01: Tauri v2 + WebView2) kết nối trực tiếp `agentic-engine` qua Tauri IPC không mở cổng HTTP localhost.
- **Quality Gate & Tài liệu quản trị sản phẩm:** Bộ 6 integration tests cho `agentic-engine`, GitHub Actions CI (`.github/workflows/ci.yml`), `LICENSE` (MIT), `docs/ROADMAP.md`, và `docs/BACKLOG.md`.

### Changed
- Chuyển model local mặc định sang `Qwen3-4B-Instruct-2507-Q4_K_M.gguf` (`qwen3-4b-instruct-2507`).
- Đóng băng giao diện HTTP localhost (`agentic-computer web`) để tập trung phát triển Windows 11 Desktop App.

## [0.1.0-alpha.1] — 2026-12-04

### Added
- Bản phát hành Browser-first Alpha với Cargo workspace (`crates/core`, `crates/browser-cdp`, `crates/planner`, `crates/cli`, `fixtures/service-request`, `fixtures/contact-form`).
- Đạt 8/8 ca nghiệm thu bắt buộc (`ALPHA-01` → `ALPHA-08`), 10 lượt replay offline liên tiếp ghi nhận `0` lần gọi model (trung vị `731.5 ms`).
- Web Dashboard cục bộ (`agentic-computer web`), Workflow JSON v2 cho form web ngoài (SSRF IPv4 pinning), Durable Submission Journal chống gửi trùng và Human-in-the-loop Correction flow.
- Đóng gói demo CLI Windows x64 (`scripts/package-windows.py`, `docs/WINDOWS-DEMO.md`).
