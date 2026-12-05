# Agentic Computer Desktop (Windows 11 — Tauri v2)

Ứng dụng Desktop độc lập của **Agentic Computer** xây trên **Tauri v2** (ADR-01), nhúng trực tiếp các crate lõi Rust (`agentic-core`, `agentic-engine`, `agentic-browser-cdp`, `agentic-planner`) và giao tiếp qua **Tauri IPC** (không mở cổng HTTP `127.0.0.1`).

## Yêu cầu trên Windows 11 x64

- Rust stable (`rustup`), MSVC Build Tools (Visual Studio Build Tools C++), và WebView2 Runtime (đã cài sẵn trên Windows 11).
- Tauri CLI v2:
  ```powershell
  cargo install tauri-cli --version "^2" --locked
  ```
- Chrome hoặc Chromium (có thể đặt biến môi trường `CHROMIUM_BIN` nếu cài ở đường dẫn tùy chỉnh).
- Để dùng Qwen local: chạy `llama-server` trên `127.0.0.1:8080` (hoặc cấu hình `AGENTIC_LLAMA_BASE_URL` / `AGENTIC_LLAMA_MODEL`).
- Để dùng OpenAI: đặt biến môi trường `OPENAI_API_KEY` (ứng dụng không bao giờ hiển thị plaintext API key lên giao diện hay ghi vào log).

## Chạy chế độ phát triển (Windows PowerShell)

```powershell
cd apps/desktop
cargo tauri dev
```

## Đóng gói bộ cài Windows 11 (`.msi` / `.exe`)

```powershell
cd apps/desktop
cargo tauri build
```

Bộ cài sau khi build nằm trong `apps/desktop/src-tauri/target/release/bundle/`.
