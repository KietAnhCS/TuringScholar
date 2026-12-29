# Dữ liệu dạy trợ lý chọn công cụ trong trình duyệt

Mẫu do AI viết cho project này. Cấu trúc thư mục theo gói ZAC 2026 LifeMate, **không có nội dung nào của cuộc thi**.

```text
README.md, VERSION
can_duyet/                            CSV mẫu mới, chưa ai duyệt
da_duyet/                             CSV bạn đã duyệt, tự chuyển vào đây
am_thanh/                             giọng máy đọc từng câu, và nghe.json: app nghe ra gì
train/
├── train.jsonl                       mẫu có nhãn
├── train_tools_catalog.json          schema 8 công cụ của trợ lý, kèm lời nhắc hệ thống
├── audio/<id>/                       <id>.wav: câu cần xử lý; <id>_u1.wav…: các lượt trước
└── train_environment/<id>/state.json tab đang mở lúc người dùng nói
dev/, test/                           giống train; test có thêm sample_submission.jsonl
```

`train`, `dev`, `test` do máy tạo từ CSV (65/15/20), mỗi lần tạo lại sẽ ghi đè, đừng sửa tay.
`VERSION` ghi `reviewed: NO` nghĩa là bản nháp để xem cấu trúc; `train_lora.py` không chịu học từ bản đó.

500 mẫu đầu (m001–m500) được chủ project duyệt **gộp một lượt** ngày 28/12/2026, chưa đọc từng câu.

## Cách duyệt

Mở CSV trong `can_duyet` bằng Excel, đọc `spoken_text` rồi xem `correct_command` có đúng ý không.

- Đúng: ghi `x` vào cột `approved`.
- Sai: sửa `correct_command` rồi ghi `x`, hoặc ghi `no` để loại. Để trống cũng là loại.

Lưu lại dạng **CSV UTF-8**, chuyển tệp sang `da_duyet`, rồi chạy ở `services/assistant`:

    python colab/am_thanh.py
    python colab/du_lieu.py chia

`correct_command` viết là `công_cụ | tham_số=giá trị`, nhiều lệnh nối bằng `>>`. Các lượt trong `previous_turns` bắt đầu bằng `User:` hoặc `Assistant:`, cách nhau bằng `||`.

## Một dòng trong `<split>.jsonl`

- `id`, `group`, `reviewed`: mã, nhóm, đã duyệt chưa.
- `audio`: tệp âm thanh, **giọng máy** (VieNeu-TTS), không phải người thật nói. `audio_text`: câu đúng.
- `asr`: Gipformer và Whisper nghe ra gì. `source` là `models` nếu hai mô hình nghe thật, `written` nếu lỗi nghe do AI nghĩ ra và ghi trong CSV (khi đó không khớp với tệp âm thanh).
- `noise`: kiểu tiếng ồn máy thêm vào (người nói phía sau, quạt, xe, xa mic, mất đầu câu) và to nhỏ ra sao.
- `input`: `speech` là mô hình học từ `asr.user_speech`, `text` là học từ câu gõ. Câu nghe sai quá nhiều thì luôn để `text`.
- `context`: `current_time`, `timezone`, `open_page` (`null` là trang chủ; địa chỉ `.example` là trang bịa).
- `history`: các lượt trước. `label.tool_calls`: các lệnh đúng, theo thứ tự.

Khác gói Zalo: không có `zaic_tools`, `tool_results`, `final_state` và `state_hash`, vì lệnh ở đây chạy trên trình duyệt thật.
