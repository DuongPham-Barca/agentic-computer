# SOFTWARE REQUIREMENTS SPECIFICATION
# AGENTIC COMPUTER – COMPUTER USE FRAMEWORK & DESKTOP APPLICATION

| Document Information | Value |
|---|---|
| Product | Agentic Computer |
| Document | Software Requirements Specification |
| Version | 1.1.0 |
| Status | Baseline for Browser-first Alpha |
| Date | 03 December 2026 |
| Product Type | Open-source Framework + Desktop Application |
| License | MIT |
| Primary Language | Rust |
| Runtime | Tokio |
| Alpha Interface | CLI và Rust library nội bộ |
| Browser Automation | Chromium qua Chrome DevTools Protocol |
| Architecture | Cargo workspace |

---

# 1. INTRODUCTION

## 1.1. Purpose

Tài liệu này mô tả đầy đủ yêu cầu phần mềm của Agentic Computer, một framework kết hợp ứng dụng desktop cho phép AI Agent tương tác với trình duyệt và máy tính.

Sản phẩm được thiết kế để cung cấp một execution engine độc lập, giúp developer có thể xây dựng các hệ thống Computer Use mà không phải tự triển khai toàn bộ cơ chế điều khiển, quan sát, lập kế hoạch và thực thi.

Agentic Computer có hai sản phẩm chính:

**1. Agentic Computer SDK**

Thư viện cho phép developer tích hợp Computer Use vào các ứng dụng và AI Agent khác.

**2. Agentic Computer Desktop**

Ứng dụng desktop độc lập, cho phép người dùng giao nhiệm vụ bằng ngôn ngữ tự nhiên và theo dõi AI thực hiện trực tiếp trên máy tính.

Hai sản phẩm sử dụng chung Core Engine và Runtime Architecture. Bản alpha phát hành trước dưới dạng CLI cục bộ trên Windows với Chromium. §2 xác định phạm vi bắt buộc, §21 xác định thứ tự triển khai và §22 xác định điều kiện nghiệm thu.

## 1.2. Problem Statement

Các giải pháp Computer Use hiện tại đặt ra một số thách thức:

### P1. Chi phí suy luận cao

Việc liên tục gửi screenshot cho LLM sau từng thao tác có thể làm tăng chi phí và độ trễ.

### P2. Phụ thuộc quá nhiều vào LLM

Những thao tác có thể xác định bằng code vẫn có thể tiêu tốn model calls không cần thiết.

### P3. Automation thiếu khả năng phục hồi

Website thay đổi DOM, selector hoặc giao diện có thể khiến workflow thất bại.

### P4. Khó tái sử dụng workflow

Các thao tác đã thành công chưa được chuẩn hóa thành workflow có thể tái sử dụng một cách đáng tin cậy.

### P5. Thiếu khả năng mở rộng runtime

Một số hệ thống chỉ tập trung vào browser, trong khi nhu cầu thực tế còn bao gồm các ứng dụng desktop.

### P6. Khó đo lường hiệu quả

Developer cần biết chính xác mỗi tác vụ sử dụng bao nhiêu token, mất bao lâu, thất bại ở đâu và tốn bao nhiêu chi phí.

## 1.3. Product Vision

Xây dựng một Computer Use Engine cho phép AI Agent vận hành browser và desktop một cách hiệu quả, có kiểm soát và có khả năng tự phục hồi.

**Product Vision:**

"An efficient execution engine that enables AI agents to operate computers with less inference, faster execution and greater reliability."

**Tagline:**

"Less Thinking. Smarter Execution."

## 1.4. Product Principles

1. DOM-first: Ưu tiên cấu trúc dữ liệu thay vì screenshot.
2. Vision-on-demand: Chỉ sử dụng Vision khi cần.
3. Zero-LLM Action Execution: Không gọi LLM cho các thao tác đã xác định.
4. Self-healing: Tự phục hồi những lỗi automation có thể xử lý an toàn.
5. Runtime-independent: Không phụ thuộc một browser hoặc OS duy nhất.
6. Local-first: Ưu tiên xử lý và lưu trữ dữ liệu trên máy người dùng.
7. Human-controlled: Người dùng luôn có thể dừng hoặc kiểm soát hành động.

---

# 2. PRODUCT SCOPE

## 2.1. Product Components

### A. Agentic Computer Core

Chịu trách nhiệm:

- Agent orchestration.
- Execution planning.
- Action scheduling.
- Observation management.
- State management.
- Recovery.
- Workflow memory.
- Cost tracking.

### B. Browser Computer Use

Cho phép AI:

- Khởi chạy trình duyệt.
- Mở website.
- Điều hướng.
- Đọc DOM.
- Đọc Accessibility Tree.
- Click.
- Nhập liệu.
- Scroll.
- Chụp screenshot.
- Quản lý tab.
- Xử lý các workflow web.

### C. Desktop Computer Use

Cho phép AI:

- Chụp màn hình desktop.
- Nhận diện cửa sổ ứng dụng.
- Xác định vị trí thành phần giao diện.
- Click chuột.
- Di chuyển chuột.
- Nhập liệu.
- Nhấn phím tắt.
- Scroll.
- Chuyển cửa sổ.
- Theo dõi trạng thái ứng dụng.

### D. Agentic Computer Desktop App

Ứng dụng desktop cung cấp:

- AI Chat.
- Task Management.
- Browser Preview.
- Desktop Preview.
- Execution Timeline.
- Approval Management.
- Settings.
- Workflow Management.
- Cost Monitoring.

### E. Developer SDK

Cung cấp API để developer tích hợp Core Engine vào hệ thống riêng.

## 2.2. Phạm vi MVP alpha

MVP là bản **browser-first alpha** cho developer. Luồng chính đi từ yêu cầu bằng ngôn ngữ tự nhiên đến kế hoạch có kiểu, gửi một biểu mẫu trên website thử nghiệm cục bộ, kiểm chứng biên nhận và lưu workflow. Người dùng sau đó mở tiến trình CLI mới, nạp cùng workflow với dữ liệu khác và chạy lại với 0 lần gọi model.

| Hạng mục | Yêu cầu alpha |
|---|---|
| Môi trường | Windows 11 x64, một bản Chromium được ghi trong hướng dẫn demo, một tab và một tác vụ mỗi lần chạy, profile tạm riêng cho từng lần chạy |
| Giao diện | CLI có chế độ lập kế hoạch và chạy lần đầu, lệnh lưu workflow đã hoàn thành, lệnh replay theo đường dẫn tới workflow và tệp tham số, prompt duyệt và timeline trong terminal |
| Quan sát | Tóm tắt DOM có giới hạn, gồm nhãn, trạng thái và định danh ổn định của phần tử trong fixture |
| Action | Mở trang fixture, điền trường, gửi biểu mẫu qua action riêng cần duyệt, chờ và đọc biên nhận |
| Planner | Một provider LLM cấu hình được, tối đa một request lập kế hoạch mỗi lần chạy đầu. Trả về workflow có tham số và các giá trị khởi tạo tách riêng. Provider không retry tự động |
| Executor | Validate schema và tham số, kiểm tra điều kiện trước và sau, xử lý approval, timeout, hủy và lỗi theo từng bước |
| Workflow | JSON có schema version, các bước có kiểu, tham số đặt tên, quy tắc chọn đích, điều kiện trước và sau. Lưu tường minh sau lần chạy thành công |
| Bằng chứng | Event log JSONL theo run ID, tổng kết số lần gọi model, trạng thái action, quyết định duyệt và mã biên nhận |

## 2.3. Ranh giới thực thi

- Fixture là một website loopback do dự án cung cấp, có sổ ghi nhận lượt gửi để bộ kiểm thử đối chiếu. Trình duyệt chỉ được gọi origin fixture đã cấp cho run, kể cả khi redirect. Browser profile của người dùng nằm ngoài phiên demo.
- Planner chỉ trả về kế hoạch theo schema. Executor quyết định quyền dựa trên action và đích. Dữ liệu trang không cấp quyền cho action. Kế hoạch và workflow chỉ chứa các action khai báo trong schema.
- Submit phải qua approval mới ở mọi run. CLI hiển thị đích và các giá trị thực tế của lần gửi. Quyết định duyệt dùng một lần, gắn với run, đích và payload. Nếu đích hoặc payload thay đổi trước khi dispatch, quyết định cũ hết hiệu lực.
- Replay chạy trong tiến trình mới với executor không có provider. Cấu hình provider và Internet không phải điều kiện để replay. Nếu workflow sai version, điều kiện không đạt hoặc locator mơ hồ, executor trả lỗi có kiểu và dừng tại bước đó.
- Khi hủy hoặc từ chối trước dispatch, submit không được gửi. Khi submit đã được dispatch mà biên nhận không thể xác minh, hệ thống ghi kết quả chưa xác định và kết thúc run. Quyết định hủy sau dispatch chỉ chặn các bước tiếp theo.

## 2.4. Phạm vi sau alpha

Desktop app, native desktop runtime, macOS và Linux, nhiều tab hoặc concurrency, persistent browser profiles, website thật cần đăng nhập, vision, screenshot, self-healing tự động, nhiều LLM provider, SQLite, dashboard chi phí, workflow UI và phát hành SDK công khai được lên kế hoạch cho các mốc sau alpha.

Mobile, distributed workers và cơ chế bán hàng SaaS nằm ngoài phạm vi này. Các giới hạn về quyền truy cập, shell, CAPTCHA và tự động hóa trái phép tại §17 áp dụng cho mọi mốc.

---

# 3. USER PERSONAS

## 3.1. Developer

Sử dụng SDK để xây dựng ứng dụng có khả năng Computer Use.

Nhu cầu:

- API dễ sử dụng.
- Rust support.
- Dễ tích hợp.
- Có documentation.
- Có runtime adapters.
- Có ví dụ thực tế.

## 3.2. AI Agent Developer

Xây dựng AI Agent có khả năng sử dụng browser và desktop.

Nhu cầu:

- Agent loop.
- Tool calling.
- Structured actions.
- Observation.
- Memory.
- Recovery.
- Context management.

## 3.3. End User

Sử dụng ứng dụng desktop để giao nhiệm vụ cho AI.

Nhu cầu:

- Nhập yêu cầu bằng ngôn ngữ tự nhiên.
- Quan sát AI thao tác.
- Kiểm soát quá trình thực thi.
- Phê duyệt hành động.
- Xem lịch sử.
- Quản lý chi phí.

## 3.4. Enterprise Developer

Tích hợp Agentic Computer vào sản phẩm doanh nghiệp.

Nhu cầu:

- Security.
- Session isolation.
- Audit.
- Permission management.
- Policy configuration.
- Telemetry.

---

# 4. SYSTEM ARCHITECTURE

## 4.1. Kiến trúc alpha

~~~mermaid
flowchart TD
    CLI[CLI] --> OBS[DOM observation]
    OBS --> PLAN[Planner cho lần chạy đầu]
    PLAN --> MODEL[LLM provider]
    PLAN --> EX[Executor]
    WF[Workflow JSON và tham số] --> EX
    EX --> POLICY[Policy và approval]
    POLICY --> CLI
    EX --> BROWSER[Chromium CDP adapter]
    BROWSER --> SITE[Fixture loopback]
    EX --> LOG[Timeline và JSONL]
    EX --> WF
~~~

## 4.2. Ranh giới giữa các thành phần

Core định nghĩa kiểu dữ liệu workflow và interface cho browser, approval và event sink. Chromium/CDP, terminal I/O và filesystem thuộc các adapter. Planner nằm ngoài executor. Entrypoint replay chỉ nhận workflow, tham số và các adapter thực thi.

CLI quản lý vòng đời phiên, thu quyết định của người dùng và hiển thị trạng thái. Browser adapter giới hạn phiên và dữ liệu quan sát. Executor áp policy và xác minh postcondition trước khi ghi trạng thái hoàn thành. Các runtime và giao diện khác có thể tích hợp qua các interface này ở những mốc sau.

---

# 5. FUNCTIONAL REQUIREMENTS

Các FR dưới đây mô tả yêu cầu sản phẩm. Mức P0 hoặc P1 trong từng FR áp dụng cho lộ trình sản phẩm. Phạm vi cam kết của alpha được xác định theo bảng này và các bài nghiệm thu tại §22.

| FR | Áp dụng trong alpha |
|---|---|
| FR-002, FR-004, FR-005, FR-018 | Một tab Chromium, profile tạm, các thao tác và quan sát DOM ghi tại §2.2 |
| FR-006, FR-013 | Một adapter LLM, tối đa một request, validate kế hoạch trước action |
| FR-007, FR-008, FR-009 | Executor có kiểu, validation, replay không provider, timeout và hủy. Checkpoint và resume tổng quát thuộc mốc sau |
| FR-012 | Lưu và nạp JSON có version, bind tham số và kiểm tra preconditions |
| FR-016 | Approval qua CLI cho mỗi lần submit, ràng buộc đích và payload |
| FR-017, FR-019, FR-020 | Cấu hình fixture, browser, provider cho lần đầu và timeout, event log cục bộ, số lần gọi model và thời gian thực thi |
| FR-001, FR-003, FR-010, FR-011, FR-014, FR-015 | Sau alpha |

# 5.1. FR-001: Desktop Application

**Priority: P0**

Mục tiêu: Cung cấp ứng dụng desktop độc lập.

### Requirements

FR-001.1: Ứng dụng phải chạy trên hệ điều hành được hỗ trợ.

FR-001.2: Người dùng có thể mở và đóng ứng dụng.

FR-001.3: Ứng dụng phải có AI Chat Interface.

FR-001.4: Ứng dụng phải hiển thị danh sách task.

FR-001.5: Ứng dụng phải hiển thị trạng thái thực thi.

FR-001.6: Ứng dụng phải hỗ trợ tạo task mới.

FR-001.7: Ứng dụng phải hỗ trợ pause task.

FR-001.8: Ứng dụng phải hỗ trợ resume task.

FR-001.9: Ứng dụng phải hỗ trợ cancel task.

FR-001.10: Ứng dụng phải có khu vực cấu hình LLM Provider.

FR-001.11: Ứng dụng phải có khu vực cấu hình Vision Provider.

FR-001.12: Ứng dụng phải có khu vực quản lý browser.

FR-001.13: Ứng dụng phải có khu vực quản lý workflow.

FR-001.14: Ứng dụng phải có execution timeline.

FR-001.15: Ứng dụng phải hiển thị approval requests.

FR-001.16: Ứng dụng phải có emergency stop control.

### Acceptance Criteria

- Có thể cài đặt ứng dụng.
- Có thể tạo và thực thi một task.
- Có thể theo dõi trạng thái.
- Có thể dừng task.
- Không cần triển khai backend server bên ngoài để chạy chức năng local cơ bản.

# 5.2. FR-002: Browser Runtime

**Priority: P0**

Mục tiêu: Điều khiển Chromium qua browser adapter. Alpha sử dụng Chrome DevTools Protocol.

### Requirements

FR-002.1: Khởi chạy Chromium.

FR-002.2: Hỗ trợ headed mode.

FR-002.3: Hỗ trợ headless mode.

FR-002.4: Tạo browser context.

FR-002.5: Tạo page.

FR-002.6: Điều hướng URL.

FR-002.7: Quản lý nhiều tab.

FR-002.8: Đóng tab.

FR-002.9: Chuyển tab.

FR-002.10: Reload.

FR-002.11: Back/Forward.

FR-002.12: Wait for navigation.

FR-002.13: Wait for element.

FR-002.14: Hỗ trợ persistent profile tùy chọn.

FR-002.15: Hỗ trợ timeout.

FR-002.16: Hỗ trợ browser lifecycle events.

FR-002.17: Phải cách ly browser context giữa các session.

### Acceptance Criteria

- Mở được website test.
- Điều hướng được nhiều trang.
- Quản lý được tab.
- Đóng session không ảnh hưởng session khác.
- Có thể phục hồi trạng thái lỗi browser.

# 5.3. FR-003: Native Desktop Runtime

**Priority: P0**

Mục tiêu: Điều khiển các ứng dụng native trên máy tính.

### Requirements

FR-003.1: Chụp màn hình desktop.

FR-003.2: Lấy danh sách cửa sổ ứng dụng có thể truy cập.

FR-003.3: Xác định cửa sổ đang active.

FR-003.4: Lấy thông tin kích thước màn hình.

FR-003.5: Click chuột theo tọa độ.

FR-003.6: Di chuyển chuột.

FR-003.7: Double click.

FR-003.8: Mouse down/up.

FR-003.9: Nhập văn bản.

FR-003.10: Press key.

FR-003.11: Hỗ trợ keyboard shortcuts.

FR-003.12: Scroll.

FR-003.13: Chuyển active window.

FR-003.14: Xác định thay đổi trạng thái màn hình.

FR-003.15: Hỗ trợ dừng thao tác ngay lập tức.

FR-003.16: Kiểm tra quyền OS trước khi sử dụng.

FR-003.17: Hỗ trợ giới hạn vùng điều khiển.

FR-003.18: Hỗ trợ nhiều màn hình nếu OS adapter hỗ trợ.

FR-003.19: Không tự ý thực thi shell command.

FR-003.20: Không tự ý thay đổi quyền hệ thống.

### Desktop Observation

Ưu tiên:

1. Native accessibility tree.
2. Application/window metadata.
3. Screenshot.
4. Vision model.

### Desktop Action

Ưu tiên:

1. Semantic element interaction.
2. Native accessibility interaction.
3. Coordinate-based interaction.

### Acceptance Criteria

- Chụp được màn hình.
- Click được vị trí trên ứng dụng test.
- Nhập được văn bản.
- Scroll được.
- Có thể chuyển cửa sổ.
- Có thể dừng hành động.
- Có thể nhận biết quyền OS chưa được cấp.

# 5.4. FR-004: Computer Interaction Engine

**Priority: P0**

Cung cấp interface thống nhất cho browser và desktop.

### Mouse

- Click.
- Double click.
- Move.
- Drag.
- Mouse down.
- Mouse up.

### Keyboard

- Type.
- Press.
- Key combination.
- Select all.
- Copy/paste nếu được cho phép.
- Keyboard navigation.

### Screen

- Screenshot.
- Screen dimensions.
- Coordinate mapping.
- Window selection.
- Screen region selection.

### Browser

- Navigation.
- Tab management.
- Locator interaction.
- Form interaction.
- Scroll.
- Download handling.

Mỗi action phải trả về:

- Action ID.
- Action type.
- Execution status.
- Start time.
- End time.
- Duration.
- Error nếu có.
- Validation result.

# 5.5. FR-005: Observation Engine

**Priority: P0**

Mục tiêu: Thu thập thông tin từ browser và desktop.

### DOM Observation

- Read text.
- Read attributes.
- Find element.
- Find links.
- Find buttons.
- Read form fields.
- Read element state.
- Extract selected DOM regions.

### Accessibility Observation

- Role.
- Name.
- Description.
- State.
- Enabled/disabled.
- Focused state.
- Hierarchy.

### Visual Observation

- Screenshot.
- Crop.
- Resize.
- Compare screenshot.
- Send image to Vision Provider.

### Adaptive Observation

Engine phải tự lựa chọn phương pháp quan sát phù hợp.

Ví dụ:

Yêu cầu đọc tiêu đề website:

DOM → lấy document.title.

Không cần screenshot.

Yêu cầu nhận diện icon trong một ứng dụng native:

Accessibility → kiểm tra semantic metadata.

Nếu không đủ:

Screenshot → Vision.

### Context Control

- Giới hạn kích thước observation.
- Không gửi toàn bộ DOM mặc định.
- Không gửi toàn bộ screenshot mặc định.
- Loại bỏ thông tin không liên quan.
- Có metadata về nguồn observation.

# 5.6. FR-006: Agent Planner

**Priority: P0**

Mục tiêu: Chuyển yêu cầu thành execution plan.

Requirements:

- Nhận natural language.
- Phân tích mục tiêu.
- Xác định runtime.
- Xác định các bước.
- Xác định preconditions.
- Xác định postconditions.
- Xác định hành động cần approval.
- Sinh structured execution plan.
- Hỗ trợ replanning.
- Giới hạn số lần gọi LLM.

Planner phải xuất execution plan theo schema có kiểm tra.

Ví dụ:

```json
{
  "goal": "Open a website and read its title",
  "runtime": "browser",
  "steps": [
    {
      "type": "navigate",
      "url": "https://example.com"
    },
    {
      "type": "extract",
      "target": "document.title"
    },
    {
      "type": "return_result"
    }
  ]
}
```

Planner không được trực tiếp điều khiển browser hoặc OS.

Planner chỉ sinh kế hoạch; Execution Engine chịu trách nhiệm thực thi.

# 5.7. FR-007: Zero-LLM Action Engine

**Priority: P0**

Đây là thành phần cốt lõi tạo lợi thế cạnh tranh.

Requirements:

- Thực thi action không cần LLM.
- Hỗ trợ action batching.
- Hỗ trợ execution plan.
- Hỗ trợ deterministic workflow.
- Không gọi LLM sau mỗi action.
- Chỉ replanning khi cần.
- Hỗ trợ giới hạn LLM calls.
- Theo dõi số lần gọi model.
- Cho phép chạy workflow không sử dụng LLM.

Nguyên tắc:

LLM lập kế hoạch.

Engine thực thi.

Validator kiểm tra.

LLM chỉ tham gia lại khi xuất hiện tình huống cần suy luận.

Không được hiểu Zero-LLM là mọi task đều không cần LLM. Mục tiêu là loại bỏ những lần gọi không cần thiết.

# 5.8. FR-008: Execution Engine

**Priority: P0**

Requirements:

- Execute plan.
- Track action.
- Validate action.
- Handle timeout.
- Handle cancellation.
- Handle pause/resume.
- Handle failure.
- Maintain execution state.
- Support checkpoints.
- Record action history.
- Support execution limits.

### Task States

```text
CREATED
PLANNING
READY
RUNNING
WAITING_APPROVAL
PAUSED
RECOVERING
COMPLETED
FAILED
CANCELLED
TIMED_OUT
```

### Action States

```text
PENDING
RUNNING
SUCCEEDED
FAILED
SKIPPED
REQUIRES_APPROVAL
CANCELLED
```

Task chỉ được đánh dấu COMPLETED khi điều kiện hoàn thành đã được xác minh.

# 5.9. FR-009: Action Validation

**Priority: P0**

Mục tiêu: Không xem việc thực hiện action là bằng chứng của thành công.

Requirements:

- Mỗi action quan trọng có postcondition.
- Có thể kiểm tra element state.
- Có thể kiểm tra URL.
- Có thể kiểm tra nội dung.
- Có thể kiểm tra window state.
- Có thể kiểm tra kết quả screenshot.
- Trả về validation status.

Ví dụ:

Click nút Submit không đồng nghĩa submit thành công.

Engine phải xác nhận kết quả sau khi click.

# 5.10. FR-010: Self-Healing Engine

**Priority: P1**

Requirements:

- Detect selector failure.
- Detect missing element.
- Detect page state changes.
- Detect timeout.
- Recheck DOM.
- Recheck Accessibility Tree.
- Try safe locator alternatives.
- Use Vision fallback.
- Replan if needed.
- Limit retries.
- Record recovery result.

### Recovery Strategy

1. Retry locator ban đầu khi phù hợp.
2. Kiểm tra DOM.
3. Tìm locator theo role.
4. Tìm locator theo accessible name.
5. Tìm locator theo label.
6. Kiểm tra quan hệ DOM.
7. Dùng Vision nếu cần.
8. Yêu cầu LLM hỗ trợ khi không thể giải quyết bằng quy tắc.

Không tự ý thay đổi mục tiêu hành động.

Không retry mù quáng đối với hành động có tác dụng phụ.

# 5.11. FR-011: Vision Engine

**Priority: P1**

Requirements:

- Screenshot input.
- Image preprocessing.
- Crop.
- Resize.
- Vision provider interface.
- Structured output.
- Bounding box.
- Confidence score.
- Cost tracking.
- Timeout.
- Error handling.

Vision phải hỗ trợ browser và desktop.

Vision không được tự động chạy liên tục.

# 5.12. FR-012: Workflow Memory

**Priority: P1**

Requirements:

- Save workflow.
- Read workflow.
- Update workflow.
- Delete workflow.
- Version workflow.
- Store preconditions.
- Store postconditions.
- Store successful execution history.
- Store failure history.
- Validate workflow before reuse.
- Support workflow templates.

Memory không được mặc định xem workflow cũ là luôn đúng.

Khi website hoặc ứng dụng thay đổi, workflow phải được kiểm tra trước khi chạy lại.

# 5.13. FR-013: LLM Provider Adapter

**Priority: P0**

Requirements:

- Provider interface.
- Text generation.
- Structured output.
- Tool calling khi provider hỗ trợ.
- Timeout.
- Retry.
- Token tracking.
- Model selection.
- Provider switching.
- Secure credential storage.

Provider dự kiến:

- OpenAI.
- Anthropic.
- Google Gemini.
- Local models.
- Custom providers.

Không phụ thuộc API hoặc SDK riêng của một nhà cung cấp trong Core Engine.

# 5.14. FR-014: Vision Provider Adapter

**Priority: P1**

Requirements:

- Image input.
- Structured response.
- Bounding boxes.
- Confidence.
- Model selection.
- Timeout.
- Cost tracking.
- Error handling.

# 5.15. FR-015: Workflow Management UI

**Priority: P1**

Desktop App phải hỗ trợ:

- Danh sách workflow.
- Xem chi tiết workflow.
- Chạy workflow.
- Tạm dừng workflow.
- Xóa workflow.
- Xem execution history.
- Xem tỷ lệ thành công.
- Quản lý version.

# 5.16. FR-016: Human Approval & Safety

**Priority: P0**

Hệ thống phải phân loại hành động theo mức độ rủi ro.

| Risk Level | Ví dụ | Default Policy |
|---|---|---|
| Low | Navigate, read, scroll | Tự động |
| Medium | Fill form, thay đổi draft | Theo policy cấu hình |
| High | Send, publish, delete, purchase | Bắt buộc approval |

Requirements:

- Pause before protected action.
- Display action details.
- Approve.
- Reject.
- Cancel.
- Record approver.
- Record timestamp.
- Record decision.
- Resume after approval.

Approval phải gắn với đúng action và nội dung đã được duyệt. Nếu nội dung hoặc mục tiêu thay đổi, phải yêu cầu xác nhận lại.

# 5.17. FR-017: Telemetry & Cost Tracking

**Priority: P1**

Track:

- Total tasks.
- Successful tasks.
- Failed tasks.
- Total actions.
- LLM calls.
- Input tokens.
- Output tokens.
- Vision calls.
- Execution duration.
- Retry count.
- Recovery count.
- Estimated cost.

Metrics:

```text
computer_task_total
computer_task_success_total
computer_task_failed_total

computer_action_total
computer_action_duration_ms

computer_llm_calls_total
computer_llm_tokens_total
computer_vision_calls_total

computer_retry_total
computer_recovery_success_total

computer_task_duration_ms
computer_task_cost_estimated
```

# 5.18. FR-018: Session Management

**Priority: P0**

Requirements:

- Create session.
- Close session.
- Pause session.
- Resume supported session.
- Track runtime.
- Track session status.
- Isolate browser contexts.
- Handle browser crash.
- Handle desktop permission loss.
- Clean up temporary resources.

# 5.19. FR-019: Configuration Management

**Priority: P0**

Requirements:

- Configure LLM provider.
- Configure Vision provider.
- Configure model.
- Configure browser.
- Configure desktop permissions.
- Configure timeout.
- Configure retry limit.
- Configure maximum LLM calls.
- Configure observation strategy.
- Configure data retention.
- Configure approval policies.

# 5.20. FR-020: Audit & Logs

**Priority: P0**

Requirements:

- Record task history.
- Record action history.
- Record state changes.
- Record approval decisions.
- Record error events.
- Record provider usage.
- Support log export.
- Redact sensitive information.

---

# 6. DESKTOP APPLICATION REQUIREMENTS — SAU ALPHA

# 6.1. Application Layout

Desktop App có các khu vực:

1. Sidebar.
2. AI Chat.
3. Runtime Selector.
4. Live Preview.
5. Task Timeline.
6. Approval Panel.
7. Settings.

## 6.2. Main Workspace

Người dùng có thể:

- Tạo task.
- Nhập yêu cầu.
- Chọn Browser hoặc Desktop.
- Chọn LLM.
- Chọn Vision Model.
- Xem execution plan.
- Bắt đầu thực thi.
- Xem browser hoặc desktop preview.
- Theo dõi action.
- Approve hoặc reject.
- Stop task.

## 6.3. Browser Preview

Hiển thị:

- Current URL.
- Active tab.
- Browser state.
- Screenshot preview.
- Execution status.

## 6.4. Desktop Preview

Hiển thị:

- Screenshot desktop.
- Active window.
- Screen dimensions.
- Current action.
- Mouse position nếu có.
- Permission status.

Preview không được mặc định gửi screenshot tới LLM.

## 6.5. Task Timeline

Mỗi task có timeline:

```text
Task Created
    |
Planning
    |
Execution Started
    |
Action 1 Completed
    |
Action 2 Completed
    |
Validation
    |
Task Completed
```

Nếu có lỗi:

```text
Action Failed
    |
Recovery Started
    |
Alternative Locator Found
    |
Validation Passed
    |
Execution Continued
```

## 6.6. Settings

Các nhóm cài đặt:

- General.
- LLM Providers.
- Vision Providers.
- Browser.
- Desktop Permissions.
- Privacy.
- Storage.
- Memory.
- Cost Limits.
- Approval Policies.

---

# 7. DESKTOP USER INTERFACE REQUIREMENTS — SAU ALPHA

## 7.1. Design Principles

- Minimalist.
- Developer-friendly.
- Professional.
- Không quá nhiều thành phần gây nhiễu.
- Có trạng thái thực thi rõ ràng.
- Có khả năng quan sát trực tiếp.
- Không hiển thị dữ liệu nhạy cảm không cần thiết.

## 7.2. Main Screens

| Screen | Chức năng |
|---|---|
| Home | Tổng quan |
| Workspace | AI Computer Use |
| Browser | Browser management |
| Desktop | Desktop control |
| Tasks | Task history |
| Workflows | Workflow memory |
| Usage | Token và chi phí |
| Providers | LLM/Vision configuration |
| Settings | Cấu hình ứng dụng |

## 7.3. Interaction Requirements

- Keyboard shortcuts.
- Drag and drop nếu phù hợp.
- Search task.
- Filter history.
- Copy task result.
- Export logs.
- Clear history.
- Stop button luôn dễ truy cập.

---

# 8. OPERATING ENVIRONMENT

Alpha chạy trên Windows 11 x64 với Rust stable, Cargo và Chromium có giao diện. Hướng dẫn demo ghi phiên bản Rust và Chromium đã qua nghiệm thu. Chromium chạy với thư mục profile tạm do CLI tạo và dọn khi kết thúc.

Fixture phục vụ trên loopback và sử dụng dữ liệu giả lập. Lần chạy lập kế hoạch cần cấu hình provider và kết nối tương ứng. Replay yêu cầu CLI, Chromium, fixture, workflow và tệp tham số.

---

# 9. TECHNICAL DESIGN CONSTRAINTS

## 9.1. Rust core và adapter

Core dùng enum phân biệt action, tham số và postcondition. Schema JSON được kiểm tra trước khi có browser mutation. Các action sử dụng thao tác CDP do adapter định nghĩa. Workflow và model output không chứa JavaScript, raw CDP command hoặc shell command. Chromium và dependency CDP được bọc sau interface nội bộ để executor có thể được test độc lập.

## 9.2. Runtime isolation

Browser chỉ truy cập origin loopback được cấu hình. Adapter phải chặn yêu cầu ngoài origin và tạo profile tạm riêng. Mỗi action kiểm tra đích hiện tại trước dispatch. DOM là dữ liệu không đáng tin cậy. Dữ liệu gửi đến planner chỉ gồm yêu cầu, mô tả schema và phần DOM fixture cần thiết, đã lọc. Token provider chỉ có ở đường lập kế hoạch.

## 9.3. Approval và xác minh

Action submit tham chiếu đúng form được nhận diện duy nhất. Executor đọc lại form action, target và payload sau approval. Khi chúng khớp với nội dung đã duyệt, executor dispatch tối đa một lần cho run đó. Nếu chưa xác minh được kết quả sau dispatch, ghi lỗi OUTCOME_UNKNOWN và dừng. Browser adapter chỉ được kiểm chứng kết quả qua DOM. Bộ test dùng sổ ghi nhận của fixture như một nguồn xác minh độc lập.

---

# 10. NON-FUNCTIONAL REQUIREMENTS

Alpha áp dụng timeout, hủy, cách ly phiên, lọc dữ liệu, chính sách action và đo số lần gọi model. Các mục tiêu hiệu năng và năng lực mở rộng bên dưới được theo dõi theo lộ trình. Các ngưỡng đạt alpha nằm ở §22.

## 10.1. Performance

Mục tiêu ban đầu:

| Metric | Target |
|---|---:|
| Local action dispatch overhead p95 | ≤ 100 ms |
| DOM extraction on standard test page | ≤ 500 ms |
| Screenshot capture on standard test machine | ≤ 500 ms |
| Local task state update | ≤ 100 ms |
| Vision calls on DOM-only benchmark | 0 |
| Unnecessary LLM calls per deterministic action | 0 |

Các chỉ số phải được benchmark trong môi trường cố định.

## 10.2. Token Efficiency

- Không gửi screenshot liên tục.
- Không gửi toàn bộ DOM mặc định.
- Không gọi LLM sau mỗi action.
- Có context compression.
- Có observation filtering.
- Có model routing.
- Có token limits.

## 10.3. Reliability

- Mọi task phải có timeout.
- Mọi action phải có trạng thái.
- Mọi task phải có cancellation.
- Retry phải có giới hạn.
- Không retry hành động có tác dụng phụ khi chưa xác minh trạng thái trước đó.
- Không đánh dấu completed khi chưa validation.

## 10.4. Security

- Không lưu password dạng plaintext.
- Không log API key.
- Không log cookies.
- Không đưa authentication secrets vào prompt.
- Session isolation.
- Secure IPC.
- Domain allowlist tùy chọn.
- Action policy.
- Audit log.
- Emergency stop.

## 10.5. Privacy

- Local-first.
- Screenshot retention tùy cấu hình.
- Cho phép xóa history.
- Cho phép xóa workflow memory.
- Không mặc định upload telemetry.
- Không mặc định upload screenshot.
- Thông báo rõ dữ liệu nào được gửi tới LLM/Vision Provider.

## 10.6. Maintainability

- Rust, Cargo fmt và Clippy.
- Modular architecture.
- Unit tests.
- Integration tests.
- E2E tests.
- CI.
- Semantic versioning.
- Changelog.
- Documentation.

## 10.7. Scalability

Alpha chạy cục bộ, một run tại một thời điểm.

Kiến trúc giữ các interface để có thể chuyển thực thi sang worker ở mốc sau.

---

# 11. DATA MODEL

## 11.1. Workflow

Workflow là một kế hoạch có tham số lưu dưới dạng JSON. Rust dùng Serde để đọc các cấu trúc có kiểu. Executor kiểm tra schema version, action, trường bắt buộc và quy tắc ràng buộc tham số trước khi chạy.

~~~rust
struct Workflow {
    schema_version: u32,
    workflow_id: String,
    workflow_version: u32,
    fixture_id: String,
    parameters: Vec<ParameterSpec>,
    steps: Vec<Step>,
    completion: Postcondition,
}

enum Step {
    Navigate { route: FixtureRoute },
    Fill { target: FieldLocator, parameter: ParameterName },
    Submit { target: FormLocator },
    WaitForReceipt { expected: ReceiptCondition },
}
~~~

Đây là các kiểu chính. Route, locator, tham số và postcondition có schema riêng. Adapter ánh xạ fixture ID sang origin được cấp qua cấu hình cục bộ. Điều kiện hoàn thành của demo yêu cầu trang biên nhận có mã hợp lệ và hiển thị dữ liệu khớp với giá trị của run. Planner tách dữ liệu được yêu cầu điền khỏi kế hoạch, executor bind và kiểm tra các giá trị này trước lần chạy đầu. Khi replay, tệp tham số cung cấp toàn bộ giá trị cần điền. Workflow lưu tên tham số, schema và các bước. Giá trị đầu vào từng run, biên nhận và quyết định duyệt là dữ liệu của run.

## 11.2. Run, action và audit

| Kiểu dữ liệu | Trường chính |
|---|---|
| Run | Run ID, workflow ID và version nếu có, chế độ, trạng thái, thời gian bắt đầu và kết thúc, mã biên nhận hoặc lỗi |
| Session | Session ID, run ID, loại browser, origin được cấp |
| Action | Action ID, run ID, loại action, trạng thái, thời gian, kết quả validation, lỗi nếu có |
| Approval | Run ID, action ID, đích, dấu vân tay payload, quyết định, thời gian quyết định |
| Observation | Run ID, nguồn DOM, vùng quan sát, thời điểm |
| Telemetry | Run ID, LLM call count, vision call count, model call count, action count, thời lượng |

Model call count là tổng số request suy luận đã thử gửi cho provider, bao gồm request lỗi. Alpha sử dụng một LLM planner, nên vision call count luôn bằng 0. Bộ đếm được ghi tại đường dispatch của provider và tổng hợp theo run.

---

# 12. STORAGE REQUIREMENTS

## 12.1. Tệp cục bộ

- Lưu workflow JSON theo đường dẫn người dùng chọn, bằng thao tác ghi hoàn chỉnh hoặc báo lỗi. Chỉ cho phép lưu kế hoạch đã qua thực thi và kiểm chứng thành công.
- Lưu event log JSONL theo run ID. Giữ trạng thái, thời điểm, loại action, quyết định duyệt, mã biên nhận và bộ đếm. Log dùng dữ liệu đã lọc và loại bỏ token, cookie, toàn bộ DOM và giá trị trường form.
- Workflow giữ schema, tên tham số, locator và điều kiện. Dữ liệu cho từng lần replay đến từ tệp tham số người dùng chỉ định.

## 12.2. Secrets và dữ liệu của các mốc sau

CLI đọc key từ môi trường của tiến trình lập kế hoạch. Replay không yêu cầu key. Không ghi key vào workflow, profile hoặc log. SQLite, quản lý secret qua OS và cấu hình retention đầy đủ thuộc mốc sau.

---

# 13. ERROR HANDLING

| Error Code | Description |
|---|---|
| BROWSER_LAUNCH_FAILED | Browser launch failed |
| BROWSER_CRASHED | Browser crashed |
| SESSION_NOT_FOUND | Session missing |
| DESKTOP_PERMISSION_DENIED | Desktop permission denied |
| SCREEN_CAPTURE_FAILED | Screenshot failed |
| DESKTOP_ACTION_FAILED | Native action failed |
| NAVIGATION_TIMEOUT | Navigation timeout |
| ELEMENT_NOT_FOUND | Element not found |
| ELEMENT_NOT_VISIBLE | Element not visible |
| DOM_EXTRACTION_FAILED | DOM extraction failed |
| ACCESSIBILITY_UNAVAILABLE | Accessibility data unavailable |
| VISION_PROVIDER_FAILED | Vision provider failed |
| LLM_PROVIDER_FAILED | LLM provider failed |
| ACTION_TIMEOUT | Action timeout |
| APPROVAL_REQUIRED | Approval required |
| POLICY_BLOCKED | Policy blocked action |
| EXECUTION_CANCELLED | Task cancelled |
| RECOVERY_EXHAUSTED | Recovery exhausted |
| STORAGE_ERROR | Storage operation failed |
| WORKFLOW_SCHEMA_INVALID | Workflow version hoặc dữ liệu đầu vào không hợp lệ |
| PRECONDITION_FAILED | Điều kiện trước bước không đạt, kể cả locator mơ hồ |
| OUTCOME_UNKNOWN | Submit đã dispatch nhưng chưa xác minh được biên nhận |

Mỗi error phải có:

- Code.
- Message.
- Task ID.
- Action ID nếu có.
- Timestamp.
- Recoverable flag.
- Diagnostic metadata đã được redact.

---

# 14. USE CASES

## UC-01: Browser Computer Use

Actor: User.

1. Mở Agentic Computer.
2. Tạo task.
3. Chọn Browser Runtime.
4. Nhập yêu cầu.
5. Planner tạo execution plan.
6. User xác nhận kế hoạch nếu cần.
7. Execution Engine thực hiện.
8. Observation Engine kiểm tra kết quả.
9. Task hoàn thành.
10. Trả kết quả cho user.

## UC-02: Desktop Computer Use — sau alpha

Actor: User.

1. Mở Agentic Computer.
2. Tạo task.
3. Chọn Desktop Runtime.
4. Kiểm tra OS permissions.
5. Nhập yêu cầu.
6. Planner tạo execution plan.
7. User xác nhận kế hoạch nếu cần.
8. Desktop Worker thực hiện.
9. Screenshot hoặc accessibility data được dùng để kiểm tra.
10. Trả kết quả.

## UC-03: Zero-LLM Workflow

Actor: Execution Engine.

1. Nhận execution plan.
2. Validate plan.
3. Chạy action đầu tiên.
4. Kiểm tra postcondition.
5. Chạy action tiếp theo.
6. Không gọi LLM nếu trạng thái vẫn đúng.
7. Hoàn thành task.

## UC-04: Self-Healing — sau alpha

Actor: Recovery Engine.

1. Action thất bại.
2. Phân loại lỗi.
3. Quan sát lại môi trường.
4. Tìm giải pháp thay thế.
5. Kiểm tra tính an toàn.
6. Retry nếu phù hợp.
7. Xác minh kết quả.
8. Tiếp tục hoặc trả lỗi.

## UC-05: Vision Fallback — sau alpha

Actor: Observation Engine.

1. DOM không đủ.
2. Accessibility không đủ.
3. Capture screenshot.
4. Crop nếu cần.
5. Gọi Vision Provider.
6. Nhận kết quả.
7. Validate.
8. Tiếp tục workflow.

## UC-06: Human Approval

Actor: User.

1. Agent chuẩn bị hành động nhạy cảm.
2. Policy Engine yêu cầu approval.
3. Task chuyển WAITING_APPROVAL.
4. UI hiển thị hành động.
5. User approve hoặc reject.
6. Execution Engine tiếp tục hoặc hủy.

## UC-07: Workflow Reuse

Actor: User.

1. Chọn workflow đã lưu.
2. Engine kiểm tra version.
3. Kiểm tra preconditions.
4. Kiểm tra runtime.
5. Thực thi.
6. Validate.
7. Cập nhật execution history.

---

# 15. TESTING REQUIREMENTS

Alpha bắt buộc kiểm thử schema, executor, policy, cancellation, CDP và fixture theo §22. CI dùng planner mock cho test lặp lại. Nghiệm thu phát hành có một lượt riêng với provider thật. Các bộ kiểm thử desktop, vision và recovery toàn diện thuộc mốc tương ứng.

## 15.1. Unit Testing

- Core Engine.
- State Machine.
- Planner.
- Action Engine.
- Observation Engine.
- Recovery Engine.
- Workflow Memory.
- Policy Engine.
- Cost Tracking.
- Storage.

## 15.2. Browser Integration Testing

- Launch.
- Navigation.
- Click.
- Type.
- Scroll.
- DOM extraction.
- Accessibility.
- Screenshot.
- Tab management.
- Recovery.

## 15.3. Desktop Integration Testing

- Screen capture.
- Window detection.
- Mouse click.
- Keyboard input.
- Scroll.
- Active window.
- Permission checks.
- Emergency stop.
- Multi-monitor coordinate handling where supported.

## 15.4. Desktop App Testing

- App launch.
- IPC.
- Settings.
- Task creation.
- Task execution.
- Pause.
- Resume.
- Cancel.
- Approval.
- History.
- Storage.
- Provider configuration.

## 15.5. Security Testing

- IPC validation.
- Prompt injection handling.
- Secret redaction.
- Session isolation.
- Unauthorized action prevention.
- Permission denial.
- Screenshot privacy.
- Malicious webpage content.

---

# 16. BENCHMARK REQUIREMENTS

## 16.1. Benchmark alpha

Chạy cùng phiên bản CLI, Chromium và fixture trên môi trường đã ghi lại. Tách lần chạy đầu có planner khỏi 10 lượt replay. Mỗi replay dùng tiến trình, browser profile và bộ giá trị mới. Ghi số request suy luận đã thử gửi, số action, thời gian toàn run và thời gian chờ duyệt. Đối chiếu mã biên nhận và dữ liệu với sổ ghi nhận của fixture.

Báo cáo số run hoàn thành, số lượt gửi đúng, số lượt gửi dư, số model call từng run và thời gian trung vị. Chỉ tiêu đạt cho demo nằm ở §22. Kết quả benchmark phần này áp dụng cho fixture và môi trường đã công bố.

## 16.2. Benchmark sau alpha

Khi có vision và adaptive observation, so sánh các phương pháp quan sát trên cùng task, môi trường, trạng thái ban đầu và giới hạn thời gian. Ghi model và phiên bản, token, số lần gọi, chi phí, độ trễ và tỷ lệ thành công. Benchmark native desktop và benchmark cạnh tranh được thực hiện ở các mốc tương ứng.

---

# 17. SECURITY & COMPLIANCE

## 17.1. Prompt Injection

Website và ứng dụng desktop được xem là nguồn dữ liệu không đáng tin cậy.

Agent phải phân biệt:

- System instructions.
- User instructions.
- Tool outputs.
- Webpage content.
- Desktop application content.

Nội dung trang web không được phép tự thay đổi quyền hạn của Agent.

## 17.2. Sensitive Actions

Các hành động sau phải có approval mặc định:

- Send message.
- Publish post.
- Delete.
- Purchase.
- Submit external form.
- Change account settings.
- Transfer files ra ngoài.
- Các hành động có hậu quả pháp lý hoặc tài chính.

## 17.3. OS Security

Desktop runtime phải:

- Chỉ sử dụng quyền được cấp.
- Không tự nâng quyền.
- Không tự vô hiệu hóa bảo mật hệ thống.
- Không chạy command tùy ý.
- Không truy cập vùng bị giới hạn.
- Có cơ chế dừng khẩn cấp.

## 17.4. Website Compliance

Framework không được thiết kế để:

- Vượt CAPTCHA.
- Né rate limit.
- Bypass authentication.
- Vượt quyền truy cập.
- Scrape dữ liệu trái phép.
- Spam hoặc tự động tương tác trái phép.

---

# 18. PROJECT STRUCTURE

~~~text
agentic-computer/
├── Cargo.toml
├── Cargo.lock
├── crates/
│   ├── core/          # Workflow, policy, validation, executor và interface
│   ├── browser-cdp/   # Chromium lifecycle, DOM observation và action adapter
│   ├── planner/       # Structured plan và adapter cho một LLM provider
│   └── cli/           # Terminal I/O, lưu workflow và chọn chế độ thực thi
├── fixtures/
│   └── service-request/
├── tests/
└── docs/
~~~

---

# 19. TECHNOLOGY STACK

| Layer | Công nghệ alpha |
|---|---|
| Ngôn ngữ và build | Rust stable, Cargo workspace |
| Async và CLI | Tokio, Clap |
| Browser | Chromium qua CDP. Dùng chromiumoxide sau khi pass spike về launch, giới hạn origin và vòng đời phiên |
| Schema và storage | Serde, serde_json, workflow JSON, event log JSONL |
| Fixture và test | HTTP server cục bộ bằng Rust, Cargo tests, Chromium E2E |

Adapter được xác nhận ở milestone 1 trước khi khóa dependency và bản Chromium cho demo. [Chromiumoxide](https://github.com/mattsse/chromiumoxide)

---

# 20. RELEASE & DISTRIBUTION

Alpha có version ứng dụng mục tiêu **0.1.0-alpha.1**. Gói phát hành gồm CLI Windows x64, fixture, dữ liệu mẫu và hướng dẫn tái lập demo. Hướng dẫn chỉ rõ bản Chromium đã kiểm thử, cách chạy lần đầu, cách bỏ cấu hình provider khi replay và cách đọc audit log.

Mã nguồn của dự án dùng MIT License. Kiểm tra và ghi nhận license của dependency đi kèm gói phát hành. Việc phân phối SDK công khai, desktop installer và thêm hệ điều hành được xét sau alpha.

---

# 21. DEVELOPMENT ROADMAP

| Mốc | Phần triển khai | Điều kiện chuyển mốc |
|---|---|---|
| 1. Fixture và CDP | Cargo workspace, form và sổ gửi loopback, profile tạm, DOM snapshot, vòng đời Chromium | Trên Windows 11 x64 mở được fixture, đọc đúng trường, thoát và dọn profile. Origin ngoài fixture bị chặn |
| 2. Executor và replay | Workflow JSON có kiểu, tham số, policy, approval, audit, timeout và cancellation. Dùng workflow viết tay để test trước | Replay bằng tiến trình mới với dữ liệu khác và không cấu hình provider. Fixture ghi đúng một lượt gửi sau duyệt |
| 3. Planner và lưu workflow | Một provider, structured plan có giới hạn, kiểm chứng kết quả và lưu kế hoạch đã tham số hóa | Một yêu cầu tiếng Việt sinh kế hoạch hợp lệ, chạy đến biên nhận và lưu được workflow dùng cho mốc nghiệm thu |
| 4. Nghiệm thu và phát hành | Chạy toàn bộ ca §22, benchmark trên Windows, đóng gói CLI và hướng dẫn demo | Tất cả ca bắt buộc đạt, log và lệnh tái lập đi kèm bản alpha |

Sau alpha, ưu tiên mở rộng workflow browser sang nhiều fixture thực tế hơn, rồi đánh giá recovery và lựa chọn giao diện desktop. Native desktop và thêm nền tảng có mốc độc lập.

---

# 22. ACCEPTANCE CRITERIA

## 22.1. Kịch bản demo chính

1. Khởi động fixture yêu cầu hỗ trợ trên loopback với hai trường **Tên** và **Nội dung**. Sổ ghi nhận bắt đầu rỗng.
2. Trong CLI, yêu cầu bằng tiếng Việt để gửi form thử nghiệm cho **An** với nội dung **Cần kiểm tra đơn A01**. Planner gửi đúng một request, sinh kế hoạch có tham số và được executor validate.
3. CLI hiển thị đích và dữ liệu đang chuẩn bị gửi. Kiểm thử viên đối chiếu sổ ghi nhận còn rỗng rồi xác nhận. Fixture ghi đúng một lượt và hiển thị biên nhận. Executor xác minh biên nhận và giá trị hiển thị rồi mới đánh dấu COMPLETED. Người dùng lưu workflow.
4. Đóng tiến trình CLI, gỡ cấu hình provider và chặn lưu lượng ngoài loopback. Chạy lại workflow đã lưu qua CLI mới với **Bình** và **Cần kiểm tra đơn B02**. CLI tạo profile tạm mới. Quyết định duyệt của run trước không được dùng lại.
5. Xác nhận lần hai sau khi kiểm tra đích và payload mới. CLI trả về mã biên nhận mới khớp với bản ghi của fixture. Tổng kết replay ghi **model_calls = 0**, **llm_calls = 0**, **vision_calls = 0**. Sổ ghi nhận có đúng hai lượt gửi với dữ liệu tương ứng.

## 22.2. Điều kiện bắt buộc

| ID | Ca nghiệm thu | Điều kiện đạt |
|---|---|---|
| ALPHA-01 | Lần đầu có planner thật | Một request suy luận được thử gửi. Kế hoạch qua schema, chờ duyệt, hoàn thành khi có biên nhận đúng. Tệp workflow có version và tên tham số. Các giá trị mẫu và quyết định duyệt của run đầu không nằm trong tệp |
| ALPHA-02 | Replay giá trị mới | Tiến trình và profile mới, cùng workflow đã lưu, dữ liệu mới, provider vắng mặt và mạng ngoài loopback bị chặn. Có đúng một lượt gửi mới, có approval mới và cả ba bộ đếm bằng 0 |
| ALPHA-03 | Bằng chứng độc lập về replay | Test tích hợp kiểm tra không có lần gọi ở biên planner/provider, đồng thời đối chiếu event log và sổ fixture. Chạy 10 lượt replay liên tiếp với 10 bộ dữ liệu khác nhau. Cả 10 hoàn thành, mỗi lượt thêm đúng một bản ghi, cả 10 có 0 model call |
| ALPHA-04 | Từ chối, hủy và hết hạn duyệt | Kiểm tra từng nhánh khi đang WAITING_APPROVAL. Sổ fixture không đổi và timeline ghi đúng lý do dừng |
| ALPHA-05 | Mất hoặc đổi đích | Locator không tồn tại hoặc khớp nhiều phần tử làm run dừng. Nếu đích hoặc giá trị form đổi sau prompt duyệt, quyết định cũ mất hiệu lực và cần duyệt lại trước dispatch. Sổ fixture không đổi khi chưa có approval hợp lệ |
| ALPHA-06 | Submit có thể đã thành công nhưng mất biên nhận | Fixture nhận một lượt gửi nhưng trì hoãn biên nhận quá timeout. CLI trả OUTCOME_UNKNOWN, không ghi COMPLETED. Sổ fixture chỉ có một lượt gửi và audit có đúng một dispatch |
| ALPHA-07 | Workflow hoặc tham số sai | Version chưa hỗ trợ, action lạ, thiếu tham số hoặc sai kiểu trả lỗi trước khi thay đổi trang. Sổ fixture không đổi, 0 model call |
| ALPHA-08 | Ranh giới và audit | Test chặn điều hướng, redirect hoặc request ngoài origin. Nội dung trang không được cấp quyền action. Log có run ID, thứ tự action, quyết định duyệt và tổng model call. Token, cookies và giá trị form không xuất hiện trong log |

CI chạy bộ replay và ca lỗi bằng workflow do planner mock tạo. Nghiệm thu phát hành chạy thêm ALPHA-01 với provider thật, rồi dùng chính workflow sinh ra từ lượt đó cho demo ALPHA-02. Báo cáo phát hành ghi phiên bản CLI, Chromium, fixture và môi trường thử.

---

# 23. DEFINITION OF DONE

Một feature được xem là hoàn thành khi:

1. Đã triển khai implementation.
2. Đã có unit tests.
3. Đã có integration tests nếu cần.
4. Có error handling.
5. Có logging.
6. Có type definitions.
7. Có documentation.
8. Có acceptance tests.
9. Không làm lộ dữ liệu nhạy cảm.
10. Đã review code.
11. Thay đổi schema workflow có version và hành vi rõ cho dữ liệu cũ.
12. Được kiểm tra trên runtime mục tiêu.

Một release chỉ được phát hành khi:

- CI pass.
- Unit tests pass.
- Integration tests pass.
- E2E tests pass.
- Security checks pass.
- Đóng gói CLI và chạy lại hướng dẫn demo thành công.
- Changelog được cập nhật.
- License audit hoàn tất.

---

# 24. FINAL PRODUCT DEFINITION

Agentic Computer là một hệ sinh thái gồm:

**Agentic Computer Core**

Execution engine điều phối AI và các hành động máy tính.

**Agentic Computer SDK**

Bộ công cụ dành cho developer.

**Agentic Computer Desktop**

Ứng dụng desktop cho phép người dùng giao nhiệm vụ và quan sát AI thao tác trên máy tính.

**Agentic Computer Runtime**

Các adapter kết nối browser và hệ điều hành.

## Product Capabilities

1. DOM-first Computer Use.
2. Zero-LLM Action Execution.
3. Adaptive Observation.
4. Self-Healing Automation.
5. Workflow Memory.
6. Multi-runtime Support.
7. Local-first Execution.
8. Cost Observability.

## Product Vision

"Make every AI agent capable of operating a computer through a fast, reliable and extensible execution engine."

## Final Positioning

Agentic Computer không cố gắng xây dựng một mô hình AI thông minh hơn Claude hoặc ChatGPT.

Sản phẩm tập trung giải quyết một vấn đề khác:

**Làm thế nào để một AI Agent có thể thực hiện nhiều công việc thực tế trên máy tính với ít lần suy luận hơn, ít chi phí hơn, độ tin cậy cao hơn và khả năng kiểm soát tốt hơn.**

---

**END OF SRS 1.1.0**

Document Status: Baseline for Browser-first Alpha.

Document Owner: Agentic Computer Project.
