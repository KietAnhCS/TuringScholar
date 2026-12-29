# TuringScholar (Tauri 2)

Bản port của trình duyệt Electron sang Tauri 2. Hợp đồng bridge, mô hình bảo mật và
các hạn chế so với Electron: [tài liệu dự án](../../docs/TuringScholar.pdf), chương trình duyệt Tauri.
Các lệnh dưới đây chạy trong thư mục chứa tệp này.

## Yêu cầu

- Windows 10/11. Tải xuống, tìm trong trang và phím tắt trên thẻ dùng WebView2 COM, chưa có bản macOS/Linux.
- Node.js, Rust (MSVC, edition 2024) và Visual Studio C++ Build Tools.
- WebView2 Runtime (Windows 11 có sẵn; bộ cài tự tải nếu máy thiếu, cần mạng).
- Docker Desktop nếu chạy backend bằng script.

```powershell
npm install
```

## Chạy

```powershell
npm start                               # backend (Docker) + giao diện (dev)
npm start -- -Backend none              # backend đã chạy sẵn
npm start -- -Backend none -Release     # mở bản đã build
npm run app                             # chỉ giao diện (tauri dev)
```

Dừng backend: `stop.bat` hoặc `docker compose down` ở gốc dự án.

Trợ lý AI (tuỳ chọn, cổng 8090) chạy riêng: `services/assistant/laptop/search_server.py`.

## Build bộ cài

```powershell
npm run app:build
```

Bộ cài NSIS (cài cho người dùng hiện tại, không cần quyền admin) nằm ở
`src-tauri\target\release\bundle\nsis\` (hoặc dưới `CARGO_TARGET_DIR` nếu có đặt).
Muốn ghi sẵn địa chỉ máy chủ AI, đặt `VITE_SERVER_URL` trước khi build: xem [tài liệu dự án](../../docs/TuringScholar.pdf).
Bộ cài chưa được ký số nên SmartScreen sẽ cảnh báo.

Bản build chạy ở origin `http://tauri.localhost`; backend và trợ lý Python đã cho phép origin này.

Dữ liệu của bản Electron (lịch sử, dấu trang, cài đặt) không được chuyển sang.

## Kiểm tra

```powershell
npm run typecheck
npm test
cargo test --manifest-path src-tauri/Cargo.toml
npm run app:build ; npm run test:ipc
```

`test:ipc` mở app thật (một cửa sổ hiện lên vài giây, dùng hồ sơ tạm), nạp một trang cục bộ
vào thẻ thường và thẻ ẩn danh rồi gọi mọi lệnh IPC từ trang đó. Tất cả phải bị từ chối;
đối chứng là cùng lệnh gọi từ vỏ giao diện phải chạy được. Mã thoát: 0 đạt, 1 thẻ web
gọi được IPC, 2 không chạy được bài test. Có thể truyền đường dẫn exe:
`npm run test:ipc -- <exe>`.

Cần chạy lại bài này sau khi sửa `src-tauri/capabilities/`, `build.rs` hoặc nâng phiên bản Tauri.
