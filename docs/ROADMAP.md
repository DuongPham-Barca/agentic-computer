# PRODUCT ROADMAP — AGENTIC COMPUTER

> **Định vị:** *"Less Thinking. Smarter Execution."* — Computer Use Execution Engine theo hướng **DOM-first, Zero-LLM Action Execution, Local-first, Human-controlled**.  
> **Tài liệu gốc:** [docs/SRS.md](SRS.md) (v1.1.0)  
> **Cập nhật lần cuối:** 2026-12-05  
> **Chủ sở hữu:** Product Owner — Agentic Computer

---

## 1. Chiến lược Sản phẩm đã Chốt

1. **Windows-first Desktop App (Local-only):** Không xây dựng web app SaaS hay đẩy lên cloud. Ưu tiên xây dựng ứng dụng Desktop độc lập cho **Windows 11 x64** (sau đó mở rộng Linux/macOS), chạy hoàn toàn cục bộ trên máy người dùng.
2. **Đóng băng `agentic-computer web`:** Dashboard HTTP trên `127.0.0.1` (`crates/cli/src/web/`) được giữ ổn định làm bản tham chiếu và **không thêm tính năng UI mới**, sẽ được thay thế khi Desktop App đạt đầy đủ tính năng tương đương.
3. **Tách lõi Rust Engine độc lập giao diện (UI-agnostic):** Toàn bộ nghiệp vụ (Workflow Library, Durable Journal, Run/Audit/Telemetry, Provider, Execution v1/v2) phải nằm trong tầng crate lõi dùng chung. **CLI** và **Desktop App** chỉ là hai lớp vỏ mỏng gọi cùng một lõi.
4. **Nguyên tắc an toàn bất biến (§2.3, §17 SRS):** Mọi hành động nhạy cảm/gửi form đều cần duyệt tươi gắn với đích và payload; không gửi trùng khi `OUTCOME_UNKNOWN`; không lưu mật khẩu hay giá trị form vào workflow/audit/journal; không vượt CAPTCHA/auth/anti-bot.

---

## 2. Hiện trạng Baseline (`0.1.0-alpha.1`)

### Đã đạt chuẩn Alpha (§22 SRS)
- **8/8 ca nghiệm thu bắt buộc pass** (`ALPHA-01` → `ALPHA-08`, ghi nhận tại `dist/acceptance-lWWNwp/acceptance.json`): 19 workspace tests + 2 release acceptance tests.
- **Zero-LLM Replay đã chứng minh độc lập:** 10/10 lượt replay offline (mạng chỉ loopback) đạt **0 model/LLM/vision calls**, thời gian trung vị **731.5 ms** (max 863 ms), bộ đếm token `llama.cpp` bất biến (`69 → 69`).
- **Cách ly & An toàn:** `OriginProxy` + `host-resolver-rules` + profile Chromium tạm tự dọn; đóng gói CLI Windows x64 (`dist/Agentic-Computer-0.1.0-alpha.1-windows-x64.zip`).

### Đã hoàn thành vượt phạm vi Alpha
- Local Web Dashboard (`crates/cli/src/web.rs`) với kiểm tra `Host`/`Origin` và CSP strict.
- Workflow JSON v2 cho form web HTML tổng quát (`crates/core/src/web_form.rs`, `crates/browser-cdp/src/web_form.rs`, `fixtures/contact-form`) có SSRF IPv4 pinning.
- Durable Submission Journal (`crates/cli/src/web/journal.rs`) băm SHA-256 chống gửi trùng bền qua restart.
- Correction Flow (`crates/cli/src/web/correction.rs`) cho người dùng sửa lỗi validation HTTP 400/422 mà không gọi lại LLM.
- Hỗ trợ Qwen3-4B local qua `llama.cpp` không cần API key (`crates/planner/src/local.rs`).

### Khoảng trống cần giải quyết ở các mốc tiếp theo
- Nghiệp vụ v2/Journal/Library đang dính chặt vào `crates/cli/src/web/`, chưa dùng chung được cho CLI và Desktop App.
- Thiếu CRUD workflow (đổi tên, xóa), thiếu luồng đối chiếu gỡ chặn `OUTCOME_UNKNOWN`, thiếu nút Cancel/Emergency Stop trong UI.
- Audit JSONL chưa có `timestamp`, `duration_ms` và `input_tokens`/`output_tokens`.
- Form web v2 chưa hỗ trợ trang nhiều `<form>`, `checkbox`/`radio`, xác nhận `contains`, SPA/JS động hay multi-step workflow.
- Chưa có Desktop App Windows 11, Self-Healing, Vision-on-demand, Native Desktop Runtime và CI tự động.

---

## 3. Lộ trình Phát triển 3 Giai đoạn

```mermaid
flowchart LR
    A["0.1.0-alpha.1<br/>CLI Alpha + Prototype Web UI<br/>(Done)"] --> B["v0.2<br/>Rust Engine Chung +<br/>Windows Desktop App v1 +<br/>Web Forms v2.1"]
    B --> C["v0.3<br/>Live CDP cho SPA/JS +<br/>Multi-Step v3 +<br/>Self-Healing + SDK"]
    C --> D["v0.4+<br/>Adaptive Vision +<br/>Windows Native Desktop Runtime +<br/>Installer"]
```

### Mốc 1: `v0.2` — Shared Rust Engine, Windows Desktop App v1 & Web Forms v2.1 *(4–6 tuần)*
**Mục tiêu sản phẩm:** Đưa ra ứng dụng **Agentic Computer Desktop đầu tiên chạy trên Windows 11** dùng chung hoàn toàn tầng lõi Rust với CLI, xử lý ổn định các form web cổ điển thực tế với vòng đời workflow và audit đầy đủ.

- **Phạm vi chính:**
  - Tách tầng Rust Engine dùng chung (UI-agnostic): Workflow Library CRUD, Durable Journal + Reconcile, Audit/Telemetry chuẩn SRS (`timestamp`, `duration_ms`, token usage), trait `LlmProvider` thống nhất (`Local` + `OpenAI` có `prepare_web`).
  - CLI đạt parity với Workflow v2 + Journal.
  - Xây dựng **Desktop App cho Windows 11 bằng Tauri v2** (ADR-01 đã chốt: Rust core nhúng + Windows WebView2) tích hợp trọn luồng: Plan → Approve → Correction → Verify → Replay, CRUD workflow, đối chiếu Journal, nút Dừng lượt chạy, chọn Provider, hiển thị thời lượng & token.
  - Mở rộng Form Web v2.1: chọn đúng form trên trang có nhiều `<form method="post">`, hỗ trợ `checkbox`/`radio`, xác nhận `contains` (giữ chống echo), tương thích ngược file v2 cũ.
  - Thiết lập CI tự động (`fmt`, `clippy`, `test`), bổ sung integration test cho Engine, thêm `LICENSE` và `CHANGELOG.md`.
- **Tiêu chí thành công (Success Metrics / Acceptance Criteria):**
  - Mở 1 ứng dụng Desktop trên Windows 11 chạy trọn luồng **Plan → Approve → Verify → Replay** mà **không cần mở cổng HTTP `127.0.0.1`**.
  - **100%** Workflow v2 tạo từ Desktop App chạy replay được bằng CLI (và ngược lại) với `model_calls = 0`, cùng chia sẻ 1 sổ Journal chống gửi trùng.
  - Pass E2E trên **≥ 5 kịch bản form web mô phỏng** (multi-form, checkbox/radio, PRG redirect, HTTP 422 correction, `OUTCOME_UNKNOWN` + reconcile).
  - **100%** dòng audit JSONL có `timestamp` (UTC RFC 3339), `duration_ms` và token usage; 0 rò rỉ dữ liệu nhạy cảm.
  - CI tự động xanh trên mọi thay đổi.

---

### Mốc 2: `v0.3` — Live Browser (SPA/JS), Multi-Step Workflow v3, Safe Self-Healing & Rust SDK *(6–8 tuần)*
**Mục tiêu sản phẩm:** Mở rộng từ single-form HTML sang tự động hóa web hiện đại (SPA/JS, nhiều bước), có khả năng tự phục hồi an toàn và công bố **Developer SDK** cho hệ sinh thái Rust/AI Agent.

- **Phạm vi chính:**
  - **Workflow Schema v3 (Multi-Step & Typed Actions):** `Navigate`, `Click`, `Fill`, `Select`, `WaitFor`, `Extract`, `Submit` (approval-gated), `AssertPostcondition`, cùng Policy Engine phân loại rủi ro `Low` / `Medium` / `High` (FR-004, FR-008, FR-016).
  - **Live Chromium CDP cho SPA/JS:** Thực thi trực tiếp trên trình duyệt cho form render bằng JavaScript (React/Vue/Next) và submit `fetch`/XHR, giữ chặt allowlist origin/navigation và phát hiện challenge/CAPTCHA để dừng bàn giao người dùng.
  - **Browser Preview trong Desktop App:** Hiển thị trạng thái thực thi, URL hiện tại và preview trực tiếp (tuyệt đối không mặc định gửi screenshot tới LLM).
  - **Safe Self-Healing (DOM + Accessibility Tree, FR-010):** Tự phục hồi locator theo chuỗi ưu tiên an toàn (`id/name` → `role + accessible name` → `label`) cho thao tác đọc/điền không có tác dụng phụ; không bao giờ tự retry hành động `High` risk.
  - **Opt-in Authenticated Profile:** Cho phép người dùng tự mở trình duyệt đăng nhập thủ công trong profile riêng được kiểm soát trước khi chạy workflow (không chạm mật khẩu, không bypass auth).
  - **Public Rust SDK (`agentic-computer-sdk`) & Đa Provider:** Công bố API ổn định cho developer; mở rộng provider (Local, OpenAI, Anthropic, Gemini).
- **Tiêu chí thành công (Success Metrics / Acceptance Criteria):**
  - Chạy và replay thành công workflow đa bước (≥ 3 bước, có ít nhất 1 fixture SPA/JS) với **`model_calls = 0`** khi replay.
  - Khi DOM đổi vị trí/CSS selector nhưng giữ ngữ nghĩa accessibility/label, tỷ lệ **Self-Healing thành công ≥ 85%** với **0 lượt gửi trùng** và **0 lần vượt qua approval**.
  - Developer tích hợp được SDK chạy 1 ví dụ đầy đủ trong `< 15 phút`.

---

### Mốc 3: `v0.4+` — Adaptive Vision-on-Demand, Native Desktop Runtime & Đóng gói Sản phẩm *(8–12 tuần)*
**Mục tiêu sản phẩm:** Hoàn thiện đầy đủ 2 trụ cột cuối của SRS: quan sát thích ứng có kiểm soát chi phí và điều khiển ứng dụng native trên Windows, kèm trải nghiệm cài đặt chuẩn end-user.

- **Phạm vi chính:**
  - **Adaptive Observation & Vision-on-Demand (FR-005, FR-011, FR-014):** Chỉ chụp/crop screenshot và gọi Vision model khi DOM + Accessibility không đủ, có giới hạn số lần gọi và ước tính chi phí.
  - **Native Desktop Runtime cho Windows 11 (FR-003):** Ưu tiên Windows UI Automation (Accessibility-first), kiểm tra quyền OS, giới hạn vùng điều khiển, và **Global Emergency Stop** (phím tắt toàn cục).
  - **Lưu trữ & Bảo mật nâng cao (§12.2):** SQLite cho lịch sử chạy, tỷ lệ thành công và versioning workflow; lưu API key qua **Windows Credential Manager / OS Keychain**.
  - **Đóng gói & Đa nền tảng:** Bộ cài Windows (`.msi`/`.exe`) kèm hướng dẫn/quản lý runtime cục bộ; mở rộng dần sang Linux/macOS.
- **Tiêu chí thành công (Success Metrics / Acceptance Criteria):**
  - Benchmark so sánh (§16.2): tiêu tốn **≤ 20% số lần gọi LLM/Vision** so với baseline screenshot-loop thuần trên cùng bộ task với tỷ lệ thành công tương đương hoặc cao hơn.
  - Cài đặt và chạy được trên máy Windows 11 sạch không cần cấu hình backend bên ngoài; **Emergency Stop** ngắt hành động trong **`< 200 ms`**.

---

## 4. Quyết định Kiến trúc đang Mở (Open Decisions)

| ID | Quyết định | Phương án cân nhắc | Thời điểm chốt | Trạng thái |
|---|---|---|---|---|
| **ADR-01** | **UI Stack cho Windows Desktop App** | **A. Tauri v2 (Đã chọn)** *(nhúng trực tiếp Rust engine `agentic-engine`, tận dụng WebView2 có sẵn trên Windows 11 và tái sử dụng giao diện tiếng Việt từ `web/`)*<br>**B. Pure Rust GUI** *(Không chọn ở v0.2)* | Trước **S1-2** | **Accepted: Tauri v2 (Rust core + Windows WebView2)** |
| **ADR-02** | **Chiến lược quản lý `llama.cpp` trên Windows Desktop** | Tự động phát hiện/khởi chạy sidecar `llama-server` trong app vs. kết nối endpoint local có sẵn + BYOK | Trước phát hành **`v0.2`** | Planned |
