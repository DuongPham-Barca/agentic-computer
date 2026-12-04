# Agentic Computer

Agentic Computer là bản alpha tự động hóa biểu mẫu theo hướng **browser-first**. Ứng dụng đọc form, dùng Qwen chạy cục bộ để tạo workflow từ yêu cầu tiếng Việt, yêu cầu người dùng duyệt trước khi gửi, rồi lưu workflow để chạy lại với dữ liệu mới. Lượt replay dùng workflow JSON đã lưu và ghi nhận **0 lần gọi model**.

> **Trạng thái:** alpha phục vụ demo và kiểm thử. Hãy thử với dữ liệu và biểu mẫu mà bạn có quyền sử dụng; luôn kiểm tra phiếu duyệt trước khi gửi.

## Tính năng hiện có

- **Web dashboard:** tạo workflow bằng Qwen local, chọn workflow đã lưu, replay, xem biên nhận và số lần gọi model.
- **Duyệt trước khi gửi:** hiển thị đích và các giá trị của form. Mỗi lượt gửi, kể cả replay, cần duyệt riêng.
- **Khôi phục sau khi mở lại:** thư viện workflow và sổ lượt gửi chưa xác minh được đọc từ đĩa khi dashboard khởi động.
- **Chặn gửi trùng:** nếu một lượt gửi có kết quả `OUTCOME_UNKNOWN`, cùng dữ liệu đến cùng đích bị chặn trước `POST`, kể cả sau khi khởi động lại.
- **CLI:** `probe` đọc DOM của fixture; `plan` tạo workflow JSON v1; `replay` chạy workflow v1 với tham số mới mà không gọi model.

## Yêu cầu

- Ubuntu trong WSL, Rust stable với Cargo, Chrome hoặc Chromium bản Linux.
- Để tạo workflow bằng Qwen local: llama.cpp `llama-server` và file `Qwen3-4B-Instruct-2507-Q4_K_M.gguf`. Bản cài trên máy này nằm trong `.agentic/local/`; script sẽ báo lỗi nếu thiếu runtime hoặc model.
- Dashboard chỉ lắng nghe trên `127.0.0.1`. Không cần OpenAI API key khi dùng Qwen local.

Chạy các lệnh dưới đây từ **thư mục gốc repo**. Nếu đã cài Chromium ở vị trí khác, sửa `CHROMIUM_BIN` cho đúng.

```bash
cd "/home/acer/projects/Tổng Hợp Project/agentic-computer"
export PATH="$HOME/.cargo/bin:$PATH"
export CHROMIUM_BIN="$HOME/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome"
```

## Demo nhanh trên WSL

Mở hai terminal WSL tại thư mục gốc repo.

**Terminal 1 — Qwen local**

```bash
bash scripts/serve-local-model.sh
```

Script khởi chạy `llama-server` trên `127.0.0.1:8080` và chạy cho đến khi nhấn Ctrl+C. Có thể đổi endpoint loopback qua `AGENTIC_LLAMA_BASE_URL` và bí danh model qua `AGENTIC_LLAMA_MODEL`.

**Terminal 2 — dashboard**

```bash
export PATH="$HOME/.cargo/bin:$PATH"
export CHROMIUM_BIN="$HOME/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome"
cargo run --locked -p agentic-computer -- web
```

Mở URL `http://127.0.0.1:<cổng>/` được in ra. Dashboard tự khởi chạy một fixture yêu cầu hỗ trợ trên một cổng loopback khác.

1. Để trống **URL form** và nhập: `Gửi yêu cầu hỗ trợ cho Nguyễn An với nội dung "Cần kiểm tra đơn A01".` Chọn **Tạo workflow**.
2. Xem đích và dữ liệu trên phiếu duyệt, rồi chọn **Duyệt và gửi**. Khi có biên nhận, dashboard lưu workflow.
3. Trong **Workflow đã lưu**, chọn workflow vừa tạo. Nhập tên và nội dung khác ở **Chạy lại workflow**, chọn **Chạy lại workflow**, kiểm tra phiếu duyệt và gửi.
4. Đối chiếu biên nhận mới và chỉ số **0 lần gọi model** ở mục replay.

Muốn kiểm tra khôi phục, dừng dashboard bằng Ctrl+C, chạy lại lệnh `web` trong cùng thư mục repo, rồi chọn workflow cũ từ thư viện. Thư viện được nạp khi dashboard khởi động; workflow mới tạo ở một tiến trình khác sẽ xuất hiện sau khi khởi động lại.

### Thử với form liên hệ Rust

Mở terminal thứ ba và chạy fixture liên hệ:

```bash
cargo run --locked -p agentic-contact-fixture -- --port 3000
```

Khởi động dashboard với cổng form local được cho phép:

```bash
cargo run --locked -p agentic-computer -- web --allow-local-form 3000
```

Trong dashboard, nhập URL `http://127.0.0.1:3000/intake`, dòng xác nhận `Đã nhận liên hệ của bạn` và yêu cầu tiếng Việt có họ tên, email, lời nhắn. Sau lượt gửi đầu tiên, dùng ba giá trị mới để replay. Fixture hiển thị số lần `POST` và dữ liệu đã nhận tại `http://127.0.0.1:3000/ledger`. Sổ này chỉ tồn tại trong bộ nhớ của fixture.

## Dùng CLI

CLI `plan` và `replay` làm việc với workflow JSON v1 của fixture yêu cầu hỗ trợ. Khởi chạy fixture trong một terminal:

```bash
cargo run --locked -p agentic-service-fixture
```

Trong terminal khác, thay cổng ví dụ bằng cổng fixture vừa in ra. Để tạo workflow bằng Qwen local:

```bash
cargo run --locked -p agentic-computer -- plan --provider local \
  --url 'http://127.0.0.1:54123/' \
  --request 'Gửi yêu cầu hỗ trợ cho Nguyễn An với nội dung "Cần kiểm tra đơn A01".' \
  --workflow-out .agentic/local.workflow.json
```

Sau khi duyệt và xác minh biên nhận, CLI mới công bố file workflow. Để chạy lại workflow đó với tham số mới, tạo một file JSON theo mẫu `examples/service-request.params.json` rồi chạy:

```bash
cargo run --locked -p agentic-computer -- replay \
  --url 'http://127.0.0.1:54123/' \
  --workflow .agentic/local.workflow.json \
  --params examples/service-request.params.json
```

CLI in phiếu duyệt trước khi gửi. Nhập `approve` để gửi hoặc nhấn Enter để từ chối. Kết quả replay thành công có mã biên nhận và `model_calls: 0`. Có thể dùng ngay workflow mẫu `examples/service-request.workflow.json` để thử replay mà không cần chạy Qwen.

Lệnh `probe` mở fixture bằng Chromium và in thông tin form đã đọc từ DOM:

```bash
cargo run --locked -p agentic-computer -- probe 'http://127.0.0.1:54123/'
```

Tùy chọn `--chrome <đường-dẫn>` chọn Chromium cụ thể; `--headed` mở cửa sổ trình duyệt. `plan` cũng hỗ trợ provider `openai`, cần `OPENAI_API_KEY` và có thể cấu hình `OPENAI_MODEL`, `OPENAI_BASE_URL`. Provider local không dùng API key.

## Workflow và dữ liệu lưu trên đĩa

| Dữ liệu | Vị trí mặc định | Ghi chú |
| --- | --- | --- |
| Workflow từ dashboard | `.agentic/web/workflows/*.workflow.json` | JSON v1 cho fixture tích hợp, JSON v2 cho form web khác. |
| Lượt gửi chưa xác minh | `.agentic/web/pending-submissions/` | Ghi `PENDING` trước khi cho phép `POST`; giữ `OUTCOME_UNKNOWN` khi thiếu kết quả rõ ràng. |
| Audit từng lượt chạy | `.agentic/runs/*.jsonl` | Có trạng thái, mã biên nhận và số lần gọi model. |
| Qwen và llama.cpp local | `.agentic/local/` | Tài nguyên cài trên máy; không nằm trong workflow. |

Workflow v2 lưu URL, đích `POST`, cấu trúc trường và dấu hiệu xác nhận; không lưu giá trị form hay token của lượt gửi. Sổ chặn trùng lưu khóa băm của đích và dữ liệu đã duyệt cùng metadata tối thiểu, không lưu giá trị form. Khi một lượt gửi đang chờ bị ngắt, dấu `PENDING` vẫn hiện ở **Lượt gửi cần đối chiếu**. Hãy kiểm tra kết quả tại website đích trước khi quyết định thao tác tiếp; ứng dụng không tự gửi lại lượt đó.

Workflow v1 dành cho fixture yêu cầu hỗ trợ và được chạy lại bằng CLI hoặc dashboard. Workflow v2 dành cho form web nhập qua URL và được chạy lại trên dashboard. Mỗi lần replay đều đọc workflow đã lưu, kiểm tra form hiện tại và yêu cầu duyệt mới.

## Phạm vi form web

Dashboard nhận URL HTTPS công khai trên cổng 443, hoặc đúng cổng HTTP `127.0.0.1` đã khai báo qua `--allow-local-form`. Form cần trả HTML UTF-8, có một form `POST` và đích gửi cùng origin. Người dùng nhập một dòng xác nhận xuất hiện **sau khi gửi thành công**; dòng đó không được có sẵn trên trang form.

Alpha hỗ trợ trường văn bản, email, điện thoại, URL, số, ngày, textarea, select một lựa chọn và hidden. Trang cần tải được từ phiên mới và không phụ thuộc JavaScript để tạo hoặc gửi form. Khi cấu trúc trường hoặc đích gửi thay đổi, replay dừng để tạo workflow mới. Nếu website từ chối dữ liệu và trả lý do rõ ràng, dashboard cho sửa rồi duyệt lại. Nếu thiếu biên nhận, kết quả là `OUTCOME_UNKNOWN` và cùng dữ liệu đến cùng đích bị chặn trước `POST`. Website có challenge hoặc xác minh thủ công cần được xử lý trên chính website; ứng dụng không vượt challenge.

## Kiểm thử

```bash
cargo fmt --all -- --check
cargo test --locked --offline --workspace
```

Đặt `CHROMIUM_BIN` trước khi chạy các test dùng trình duyệt. Bỏ `--offline` nếu máy chưa có dependency trong Cargo cache. Bộ test kiểm tra đọc DOM, chặn request ngoài origin, duyệt gửi, replay với form đổi vị trí, thay đổi payload, thiếu biên nhận và sổ chặn trùng bền qua lần mở lại. Hai ca nghiệm thu cần một `llama.cpp` thật hoặc namespace mạng cô lập được đánh dấu ignored trong test thông thường.

## Xử lý sự cố

| Hiện tượng | Kiểm tra |
| --- | --- |
| `Could not auto detect a chrome executable` | Đặt `CHROMIUM_BIN` tới file Chromium bản Linux hiện có, rồi chạy lại. |
| Script Qwen báo thiếu runtime hoặc model | Kiểm tra `.agentic/local/llama-runtime-path` (hoặc `llama-runtime-cpu-path`) và `.agentic/local/models/Qwen3-4B-Instruct-2507-Q4_K_M.gguf`. |
| Qwen chưa đọc đủ tên hoặc nội dung | Viết yêu cầu nêu rõ từng trường bắt buộc và giá trị của nó. |
| Form HTTPS không tải hoặc không hợp lệ | Kiểm tra URL, HTML UTF-8, đích `POST` cùng origin và dòng xác nhận. |
| `OUTCOME_UNKNOWN` hoặc **Lượt gửi cần đối chiếu** | Kiểm tra biên nhận tại website đích. Cùng dữ liệu đến cùng đích vẫn bị chặn để tránh gửi trùng. |

## Tài liệu liên quan

- [SRS](docs/SRS.md)
- [Demo CLI Windows x64](docs/WINDOWS-DEMO.md)
- [Workflow v1 mẫu](examples/service-request.workflow.json)
- [Tham số replay mẫu](examples/service-request.params.json)
