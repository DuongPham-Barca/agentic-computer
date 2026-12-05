# PRODUCT BACKLOG — AGENTIC COMPUTER

> **Lộ trình tham chiếu:** [docs/ROADMAP.md](ROADMAP.md)  
> **Đặc tả gốc:** [docs/SRS.md](SRS.md)  
> **Cập nhật lần cuối:** 2026-12-05  
> **Trọng tâm hiện tại:** Mốc `v0.2` — Shared Rust Engine (UI-agnostic) & Windows 11 Desktop App v1

---

## Quy ước Trạng thái & Ưu tiên

- **Ưu tiên:** `P0` (Bắt buộc cho mốc phát hành) | `P1` (Quan trọng, thực hiện ngay sau P0) | `P2` (Mở rộng sau)
- **Effort:** `S` (1–2 ngày) | `M` (3–4 ngày) | `L` (5+ ngày)
- **Trạng thái:** `In Progress` | `Ready` | `Blocked (Decision)` | `Planned` | `Done`

---

## Sprint 1 (`v0.2` — Mục tiêu: Khóa tầng Engine dùng chung + Nền tảng Desktop App)

> **Quy tắc Sprint 1:** Đóng băng `crates/cli/src/web/` (không thêm tính năng UI mới vào bản HTTP localhost). Mọi nghiệp vụ mới phải xây trực tiếp trên tầng Rust Engine dùng chung để cả CLI và Desktop App cùng kế thừa.

### S1-1 — Tách tầng Rust Engine dùng chung (UI-agnostic) & CLI Parity
- **Ưu tiên:** `P0` | **Effort:** `M` | **Trạng thái:** `Done`
- **User Story:** Là developer và chủ dự án, tôi muốn toàn bộ nghiệp vụ cốt lõi (Workflow Library, Journal chống gửi trùng, Run/Audit/Telemetry, Provider, thực thi Workflow v1 & v2) nằm ở tầng Rust Engine độc lập giao diện để CLI và Windows Desktop App dùng chung một lõi không lặp code.
- **Bằng chứng hoàn thành:**
  - Tạo crate dùng chung `crates/engine` (`agentic-engine`, hoàn toàn UI-agnostic, không phụ thuộc `axum`/UI): `timestamp.rs` (UTC RFC 3339), `journal.rs` (thêm `reconcile(id)` kiểm tra chặt SHA-256 hex + `reconcile_journal_entry` ghi `JOURNAL_RECONCILED`), `library.rs` (`WorkflowLibrary`: `load`, `rename` qua sidecar `metadata.json` atomic, `delete`, `load_workflow_file` cho cả v1 & v2), `audit.rs` (`RunSession` ghi `timestamp` RFC 3339 trên mọi dòng JSONL, `duration_ms`, `input_tokens`/`output_tokens`, `WorkflowOutput`).
  - `crates/core`: bổ sung `duration_ms`, `input_tokens`, `output_tokens` vào `ReplayReport`.
  - `crates/planner`: chuẩn hóa trait `LlmPlanner` + `ConfiguredPlanner` (`ProviderKind::Local` | `ProviderKind::OpenAi`), thêm `OpenAiPlanner::prepare_web()` và trích xuất `TokenUsage` cho cả OpenAI và `llama.cpp`.
  - `crates/cli`: chuyển `run.rs`, `plan.rs`, `replay.rs`, `web.rs`, `web/external.rs` sang dùng `agentic-engine` & `ConfiguredPlanner`; gỡ `web/journal.rs` và `web/library.rs` trùng lặp; CLI `replay` hỗ trợ cả Workflow v1 & v2 (`--allow-local-form`, `--journal-dir`) dùng chung `Journal`.
  - Kiểm thử pass: `cargo fmt --all -- --check`, `cargo clippy --locked --offline --workspace --all-targets -- -D warnings`, `agentic-engine` (6/6), `agentic-planner` (4/4), `agentic-browser-cdp::web_form` (1/1), 2 CLI schema tests (`rejects_invalid_workflows_before_opening_a_browser_or_audit_file`, `alpha_07`). *(Ghi chú: bộ CDP integration test cần Chromium thực chạy bổ sung trên máy có `CHROMIUM_BIN`.)*
- **Acceptance Criteria:**
  1. Crate/tầng Engine dùng chung **không có dependency** tới `axum`, HTML/JS hay bất kỳ UI crate nào (hoàn toàn sẵn sàng cho cả Tauri v2 lẫn Pure Rust GUI).
  2. `WorkflowLibrary` hỗ trợ đầy đủ: `list`, `get`, `save`, `rename` (hoặc cập nhật tên hiển thị), `delete`; file thực tế trên đĩa được đồng bộ an toàn.
  3. `Journal` hỗ trợ `reserve` / `finish` / `contains` / `list` / `reconcile`; sau `reconcile`, audit ghi nhận sự kiện đối chiếu và khóa chặn trùng được gỡ đúng mục đã chọn mà không ảnh hưởng mục khác.
  4. `crates/planner` có interface chung hỗ trợ cả `Local` và `OpenAI` cho cả v1 lẫn v2 (`prepare_web`); trả về `input_tokens`/`output_tokens` khi provider có `usage`.
  5. Mọi dòng trong `.agentic/runs/*.jsonl` có `timestamp` (UTC RFC 3339); `ReplayReport` chứa `duration_ms`, `input_tokens`, `output_tokens`; không có giá trị form, cookie, token hay API key xuất hiện trong log/journal.
  6. CLI `replay` chạy thành công Workflow v2 (ví dụ với `agentic-contact-fixture`) với `model_calls = 0`, `llm_calls = 0`, `vision_calls = 0`, và bị chặn trước `POST` nếu trùng dữ liệu `OUTCOME_UNKNOWN` trong Journal.
  7. Toàn bộ unit & integration tests hiện có tiếp tục pass (`cargo fmt --check`, `cargo test --workspace`).

---

### S1-2 — Xây dựng Windows 11 Desktop App v1 (Tauri v2 — Thay thế Local Web UI)
- **Ưu tiên:** `P0` | **Effort:** `M` | **Trạng thái:** `In Progress (Ready for Windows 11 Build & Smoke)`
- **Quyết định kiến trúc (ADR-01 — Accepted):**
  - Chốt **Tauri v2 (Rust core + Windows WebView2)**: nhúng trực tiếp tầng `agentic-engine` từ S1-1 qua Tauri Commands/Events, tận dụng WebView2 có sẵn trên Windows 11 và tái sử dụng giao diện/CSS tiếng Việt từ `crates/cli/src/web/`. Tầng `agentic-engine` vẫn giữ nguyên tắc UI-agnostic.
- **Tiến độ & Bằng chứng hiện tại:**
  - Đã dựng đầy đủ `apps/desktop/` (`README.md`, `src-tauri/{Cargo.toml,tauri.conf.json,build.rs,capabilities/default.json,src/main.rs,src/lib.rs}`, `ui/{index.html,app.css,app.js}`).
  - Đã nối đủ 12 Tauri IPC commands + realtime event `desktop:state` trực tiếp tới `agentic-engine` (không chạy HTTP server `127.0.0.1`), bao gồm Plan/Replay v1+v2.1, Approval, Correction, Cancel/Stop, Workflow Rename/Delete/Export, Journal Reconcile, chọn Provider Local/OpenAI, hiển thị `duration_ms` & token usage.
  - Đã pass `rustfmt` và `node --check`; chưa compile crate `tauri` trong sandbox offline — **cần build & smoke test bằng `cargo tauri dev` / `cargo tauri build` trên Windows 11 (có mạng tải crate Tauri v2) để nghiệm thu đóng AC #1–#6**.
- **User Story:** Là người dùng Windows 11, tôi muốn mở một ứng dụng Desktop độc lập để tạo workflow bằng tiếng Việt, duyệt trước khi gửi, sửa dữ liệu khi website báo lỗi, quản lý danh sách workflow, dừng khẩn cấp khi cần và đối chiếu lượt gửi chưa xác minh mà không phải chạy terminal hay mở web localhost.
- **Acceptance Criteria:**
  1. Ứng dụng mở thành cửa sổ native trên Windows 11 x64, kết nối trực tiếp tầng Rust Engine (không khởi chạy HTTP server trên `127.0.0.1`).
  2. Thực hiện đầy đủ luồng chính: Tạo workflow (v1 fixture tích hợp + v2 URL ngoài) → Hiển thị phiếu duyệt (đích + giá trị + trường kỹ thuật ẩn) → Duyệt/Từ chối → Sửa dữ liệu (Correction flow khi HTTP 400/422) → Lưu workflow → Replay với `0` lần gọi model.
  3. Quản trị Workflow: hiển thị danh sách, đặt/đổi tên hiển thị, xóa workflow (có bước xác nhận), tải/xuất file JSON.
  4. An toàn & Kiểm soát: có nút **Dừng lượt chạy (Cancel/Stop)** hoạt động tức thì khi đang chạy/chờ duyệt/sửa dữ liệu; hiển thị mục `OUTCOME_UNKNOWN` và cho phép xác nhận *"Đã đối chiếu trên website — Gỡ chặn"*.
  5. Cấu hình & Quan sát: chọn Provider (`Local Qwen` / `OpenAI`, không hiển thị plaintext API key), hiển thị `model_calls`, `duration_ms` và token usage sau mỗi lượt chạy.
  6. Sau khi đạt Acceptance Criteria #1–#5, đánh dấu `agentic-computer web` là deprecated.

---

### S1-3 — Mở rộng tương thích Form Web thực tế (Workflow v2.1)
- **Ưu tiên:** `P1` | **Effort:** `M` | **Trạng thái:** `Done`
- **User Story:** Là người dùng, tôi muốn tự động hóa các biểu mẫu HTML phổ biến ngoài thực tế (trang có nhiều form như ô tìm kiếm/newsletter, form có checkbox đồng ý điều khoản hoặc nút chọn radio, và thông báo xác nhận nằm trong đoạn văn) mà vẫn giữ nguyên mức an toàn chống gửi nhầm.
- **Bằng chứng hoàn thành:**
  - `crates/core/src/web_form.rs`: bổ sung `ConfirmationMode` (`Exact`/`Contains`, mặc định `Exact`), `form_id: Option<String>` (đều dùng `#[serde(default)]` giữ tương thích ngược hoàn toàn v2 cũ), validate `checkbox`/`radio`/`select`, nâng giới hạn `MAX_WEB_FIELDS = 20`. Pass 2/2 unit tests.
  - `crates/browser-cdp/src/web_form.js` & `web_form.rs`: hỗ trợ multi-form page (lọc theo `target_action`/`target_form_id` khi replay và tự chọn form đích duy nhất khi inspect), hỗ trợ `checkbox`/`radio`, và so khớp `contains` (loại trừ form/script/hidden, giữ kiểm tra chưa tồn tại trước gửi & chống echo). Pass `node --check` và `clippy -D warnings`.
  - Đã nối vào `crates/cli/src/replay.rs` và `crates/cli/src/web/external.rs`.
- **Acceptance Criteria:**
  1. **Multi-form page:** Khi trang HTML có nhiều hơn 1 `<form method="post">`, hệ thống cho phép chọn/định danh duy nhất form mục tiêu theo `action` (và `id`/vị trí ổn định nếu cần) và lưu khóa nhận diện trong workflow; khi replay nếu form mục tiêu mất hoặc mơ hồ thì dừng an toàn trước approval.
  2. **Kiểu trường mới:** Hỗ trợ thêm `checkbox` (boolean/đồng ý điều khoản) và `radio` (chọn 1 giá trị trong nhóm cùng `name`); nâng giới hạn số trường nhập liệu hợp lý từ 12 lên 20.
  3. **Quy tắc xác nhận linh hoạt:** Hỗ trợ chế độ so khớp `contains` (chuỗi con sau khi chuẩn hóa khoảng trắng, loại trừ `<form>`, `<script>`, `<style>`, `[hidden]`, `[aria-hidden=true]`), vẫn bắt buộc kiểm tra chưa xuất hiện trước khi gửi và chống echo dữ liệu đầu vào.
  4. **Tương thích ngược (SRS DoD #11):** Các file Workflow v2 đã lưu từ bản trước vẫn nạp và replay bình thường không lỗi schema.

---

### S1-4 — Quality Gate: Engine Integration Tests, CI & Repo Hygiene
- **Ưu tiên:** `P1` | **Effort:** `S` | **Trạng thái:** `Done`
- **User Story:** Là đội phát triển, tôi muốn mọi thay đổi trên tầng Engine/Planner/Browser đều được kiểm thử tự động trên CI và repository đầy đủ tài liệu bản quyền/lịch sử phiên bản theo chuẩn DoD (§23 SRS).
- **Bằng chứng hoàn thành:**
  - `crates/engine/tests/engine_integration.rs`: 6/6 integration tests pass (`s1_4a` plan/replay v2 mock OpenAI + 0 model calls, `s1_4b` correction flow, `s1_4c` journal block + `reconcile_journal_entry`, `s1_4d` library CRUD, `s1_4e` cancel trước POST, `s1_4f` audit timestamp/tokens/redaction).
  - `.github/workflows/ci.yml`: CI tự động cho Linux + Windows (`fmt`, `clippy -D warnings`, core/engine tests, browser E2E).
  - Bổ sung `LICENSE` (MIT) và `CHANGELOG.md` tại thư mục gốc repo.
- **Acceptance Criteria:**
  1. Bổ sung **≥ 6 integration tests tự động** cho tầng Engine dùng chung: (a) Plan & Replay v2 với mock planner + `contact-form` đạt 0 model calls, (b) Correction flow HTTP 422 sửa và gửi thành công, (c) Journal chặn gửi trùng qua restart + gỡ chặn sau `reconcile`, (d) WorkflowLibrary CRUD (save/rename/delete), (e) Cancel trước `POST` không làm thay đổi ledger, (f) Audit JSONL có `timestamp`, `duration_ms`, token usage và không lộ secret/form value.
  2. Thêm `.github/workflows/ci.yml` tự động chạy `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, và `cargo test --workspace` trên mỗi push/PR.
  3. Bổ sung file `LICENSE` (MIT, khớp `Cargo.toml`) và `CHANGELOG.md` ở thư mục gốc repo, ghi nhận mốc `0.1.0-alpha.1`.

---

## Backlog Các Mốc Sau (Ưu tiên sơ bộ cho Sprint 2+ / `v0.3` / `v0.4+`)

| ID | Mốc | Hạng mục | Ưu tiên | Ghi chú |
|---|---|---|---|---|
| **B2-1** | `v0.2` | Quản lý vòng đời sidecar `llama-server` trên Windows trong Desktop App | P1 | Giảm ma sát cài đặt Qwen local cho người dùng Windows (ADR-02) |
| **B2-2** | `v0.2` | Đóng gói bản phát hành Windows x64 Desktop App + CLI v0.2 | P0 | Cập nhật quy trình từ `scripts/package-windows.py` |
| **B3-1** | `v0.3` | Workflow Schema v3 đa bước & Execution Engine tổng quát | P0 | `Navigate`, `Click`, `Fill`, `Select`, `WaitFor`, `Extract`, `Submit`, `Assert` |
| **B3-2** | `v0.3` | Live Chromium CDP Execution cho SPA/JS (React/Vue/Next) | P0 | Giữ kiểm soát origin/redirect & phát hiện CAPTCHA để dừng bàn giao user |
| **B3-3** | `v0.3` | Safe Self-Healing bằng DOM + Accessibility Tree | P1 | Chỉ cho thao tác không có tác dụng phụ; ghi `computer_recovery_success_total` |
| **B3-4** | `v0.3` | Opt-in Persistent Browser Profile cho phiên đăng nhập thủ công | P1 | Người dùng tự đăng nhập; agent không đọc/lưu mật khẩu |
| **B3-5** | `v0.3` | Browser Live Preview & Execution Timeline chi tiết trên Desktop App | P1 | Preview cục bộ, tuyệt đối không tự gửi screenshot tới LLM |
| **B3-6** | `v0.3` | Công bố Developer SDK (`agentic-computer-sdk`) + Provider Anthropic/Gemini | P1 | Kèm examples & tài liệu tích hợp `< 15 phút` |
| **B4-1** | `v0.4+` | Adaptive Observation & Vision-on-Demand có ngân sách | P1 | Benchmark tiết kiệm ≥ 80% model calls |
| **B4-2** | `v0.4+` | Windows Native Desktop Runtime (UI Automation) + Global Emergency Stop | P0 | Kiểm tra quyền OS, ngắt action `< 200 ms` |
| **B4-3** | `v0.4+` | SQLite Storage + Windows Credential Manager (OS Keychain) + Installer `.msi` | P1 | Lưu lịch sử, tỷ lệ thành công, workflow versioning |
