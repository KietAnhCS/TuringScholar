# Trợ lý giọng nói của TuringScholar

Người dùng nói hoặc gõ; trợ lý làm lệnh trên trình duyệt, hoặc trả lời dựa trên bài báo do máy tìm kiếm của dự án tìm ra. Mọi mô hình chạy trên máy, không gọi API bên ngoài.

| Bước | Dùng gì | Mã |
|---|---|---|
| Nghe | Gipformer v3 (CPU) và Whisper large-v3-turbo (GPU), ghép thành một câu | `laptop/ears.py`, `modules/asr/` |
| Hiểu lệnh | Luật trước; câu khó mới hỏi Qwen3.5-4B (6 bit) + LoRA | `laptop/commands.py`, `laptop/refs.py` |
| Trả lời | Tìm bài, đọc bài, viết từng câu, dò tên, số và ngày với bài đã đọc | `laptop/search_server.py`, `laptop/rerank.py`, `laptop/grounding.py` |
| Nói | VieNeu-TTS v3 Turbo bản 8 bit, phát cuốn chiếu (CPU) | `laptop/tts.py` |

Cách hoạt động và giới hạn: [tài liệu dự án](../../docs/TuringScholar.pdf), chương Trợ lý.

## Cài và chạy

Cần Windows, Python 3.12, GPU NVIDIA từ 8 GB VRAM, 16 GB RAM và khoảng 12 GB ổ đĩa. Mô hình không nằm trong kho mã, phải tải về.

```powershell
pip install torch==2.10.0 --index-url https://download.pytorch.org/whl/cu126
pip install -r laptop/requirements.txt
python laptop/fetch.py            # Gipformer, Whisper, LoRA
python laptop/fetch_llama.py      # llama.cpp, Qwen3.5-4B, bge-m3
python laptop/search_server.py    # http://127.0.0.1:8090; start.bat ở thư mục gốc cũng tự bật
```

CPU không có lệnh VNNI mà giọng đọc bị méo thì đặt `LIFEMATE_TTS=fp32`.

## Kiểm thử và chấm điểm

```powershell
python -m pytest laptop/tests tests
python laptop/eval_assistant.py --help      # cần máy tìm kiếm và trợ lý đang chạy
```

Ba bài test trong `tests/test_merge_t3m.py` cần quyền tạo symlink: trên Windows phải bật Developer Mode. Bộ đề ở `laptop/eval/`.

## Huấn luyện (chưa chạy)

`colab/` dạy Qwen3.5-4B chọn công cụ bằng QLoRA, dùng 500 câu tự viết ở `Datafinetuning/browser`. Dữ liệu, cách train và cách chấm: [tài liệu dự án](../../docs/TuringScholar.pdf).

## Nguồn

`modules/`, `common/`, `scripts/`, LoRA và hai mô hình nghe đã tinh chỉnh là của [LifeMate](https://github.com/UnternAI/ZAIC2026-LifeMate), team TrustedAI (Nguyễn Chí Nguyện, Võ Hoàng Minh Trí, Nguyễn Trung Hậu, Lê Văn Duy). Ở đây chỉ giữ phần trợ lý cần dùng. Phần viết cho dự án này là `laptop/` và `colab/`.
