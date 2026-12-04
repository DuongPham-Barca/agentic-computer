# Agentic Computer Windows x64

Gói alpha gồm CLI, fixture yêu cầu hỗ trợ cục bộ, workflow v1 sinh trong lượt nghiệm thu với Qwen và bộ tham số demo. Chuẩn bị Windows x64 và Chrome hoặc Chromium. Giải nén ZIP vào một thư mục người dùng có quyền ghi.

## Chạy demo

1. Mở PowerShell trong thư mục vừa giải nén và chạy fixture.

   ```powershell
   .\agentic-service-fixture.exe
   ```

2. Mở PowerShell thứ hai trong cùng thư mục. Gán URL mà fixture in ra cho biến `$fixtureUrl`; cổng bên dưới là ví dụ.

   ```powershell
   $fixtureUrl = 'http://127.0.0.1:54123/'
   .\agentic-computer.exe replay --url $fixtureUrl --workflow .\demo\workflow.json --params .\demo\params.json
   ```

3. Đọc đích và dữ liệu CLI hiển thị. Nhập `approve` để gửi vào fixture. Nhấn Enter để từ chối.
4. Kết quả cho biết mã biên nhận, đường dẫn audit và `model_calls = 0`. Với fixture mới, lượt thành công đầu tiên tạo `REQ-0001`.

Replay chạy bằng workflow đã có và Chrome có sẵn trên Windows. CLI có thể tự tìm Chrome. Nếu Chrome nằm ở vị trí khác, thêm `--chrome 'C:\đường dẫn\chrome.exe'` vào lệnh replay. Thêm `--headed` để mở cửa sổ browser và `--approval-timeout-secs 30` để đặt hạn duyệt cho lượt replay.

## Chạy lại với dữ liệu mới

Tạo một tệp JSON UTF-8 khác có hai trường chuỗi `requester` và `message`, rồi đổi đường dẫn `--params`. Dùng lại `demo\workflow.json`. Mỗi lượt cần duyệt riêng và tạo một biên nhận mới nếu thành công.

Audit mặc định nằm trong `.agentic\runs` bên dưới thư mục chạy CLI. Nếu CLI báo `OUTCOME_UNKNOWN` sau submit, kiểm tra trạng thái ở fixture trước khi quyết định có gửi thêm hay không. Dừng fixture bằng Ctrl+C trong terminal đầu tiên.

Báo cáo nghiệm thu nằm trong `acceptance.json`.
