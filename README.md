# TuringScholar

Tìm bài báo khoa học và hội nghị kiểu Google Scholar, kèm trợ lý chạy hoàn toàn trên máy. Ứng dụng desktop cho ngành công nghệ thông tin, trí tuệ nhân tạo và liên ngành xây dựng + AI.

**Tài liệu dự án: [docs/TuringScholar.pdf](docs/TuringScholar.pdf)** (nguồn LaTeX: [docs/TuringScholar.tex](docs/TuringScholar.tex)).

## Làm được gì

- **Tìm bài báo** theo từ khoá và theo nghĩa (BM25F trộn với vector `bge-m3`), lọc theo năm, hạng, có PDF.
- **Xếp hạng** theo CORE (A\*, A, B, C) và SCImago (Q1–Q4), kèm số trích dẫn và link PDF miễn phí.
- **Lọc đúng chủ đề:** Qwen 3.5 4B đọc các bài sát nhất và chỉ giữ bài đúng đủ mọi ý rồi mới xếp hạng.
- **Gõ tiếng Việt:** câu tìm được đổi thành từ khoá tiếng Anh.
- **Trợ lý** nhận chữ hoặc giọng nói: tìm bài, tóm tắt có dẫn nguồn và dò lại với abstract, tra hạng tạp chí, hạn nộp hội nghị, điều khiển trình duyệt.

Hai việc "lọc đúng chủ đề" và "gõ tiếng Việt" cần trợ lý đang chạy. Không có trợ lý thì vẫn tìm được.

## Kiến trúc

```mermaid
flowchart LR
  UI[Ứng dụng desktop<br/>Tauri + React] -->|/api/search| SE[Máy tìm kiếm<br/>Rust :8080]
  UI -->|/chat| AS[Trợ lý<br/>Python :8090]
  AS --> SE
  SE -->|vector câu tìm| EM[bge-m3 :8091]
  SE -->|dịch và lọc| AS
  AS --> LLM[Qwen 3.5 4B<br/>llama.cpp]
  CR[Crawler<br/>ml/scholar] --> DATA[(Kho bài báo)]
  DATA --> SE
```

| Thư mục | Nội dung |
|---|---|
| `apps/desktop` | Giao diện Tauri 2, React, TypeScript |
| `services/search` | Máy tìm kiếm viết bằng Rust: chỉ mục, xếp hạng, API |
| `services/assistant` | Trợ lý: nghe, hiểu lệnh, trả lời, đọc thành tiếng |
| `ml/scholar`, `ml/crawler` | Thu thập bài báo, hội nghị, bảng xếp hạng |
| `ml/semantic` | Tạo vector để tìm theo nghĩa |
| `Datafinetuning/browser` | 500 mẫu do AI viết để dạy mô hình (chưa huấn luyện chính thức) |

## Cài và chạy

Cần Windows, Docker Desktop, Node.js, Rust và Python 3.12. Trợ lý cần thêm GPU NVIDIA từ 8 GB VRAM.

Kho bài báo và mô hình **không nằm trong repo**, lần đầu phải tạo và tải về.

```powershell
pip install httpx lxml numpy psutil playwright
playwright install chromium

# Trợ lý và vector: xem services/assistant/README.md
scholar.bat        # thu thập bài báo, xếp hạng, lập chỉ mục (chạy lại để cập nhật)
start.bat          # mở máy tìm kiếm, trợ lý và ứng dụng
stop.bat           # tắt
```

`start.bat` và `scholar.bat` tìm Python của trợ lý ở `%USERPROFILE%\lifemate-venv`, đổi bằng biến `COCCOC_PYTHON`.

Tra nhanh:

```powershell
scholar.bat venue CVPR    # hạng một tạp chí hoặc hội nghị
scholar.bat deadlines     # hạn nộp bài sắp tới
```

## Nguồn dữ liệu

| Dữ liệu | Nguồn |
|---|---|
| Bài báo, số trích dẫn, link PDF miễn phí | [OpenAlex](https://openalex.org), [DBLP](https://dblp.org), [ACL Anthology](https://aclanthology.org), [arXiv](https://arxiv.org) |
| Hội nghị và hạn nộp bài | danh sách nhóm theo dõi (`ml/scholar/data/conferences.tsv`) và trang web từng hội nghị |
| Hạng hội nghị | [CORE](https://portal.core.edu.au/conf-ranks/) |
| Hạng tạp chí, điểm SJR | [SCImago](https://www.scimagojr.com/journalrank.php): trang này chặn tải tự động, bấm **Download data**, để file trong Downloads rồi chạy `scholar.bat rank` |

Google Scholar, IEEE Xplore và Scopus không cho crawl (hoặc cần khoá riêng), nên dữ liệu đến từ các nguồn mở ở trên.

## Kiểm thử

```powershell
cd services/search ; cargo test
cd apps/desktop ; npm run typecheck ; npm test
python -m pytest ml/crawler/tests ml/scholar/tests
python -m pytest services/assistant/laptop/tests    # cần môi trường Python của trợ lý
```

Mỗi dòng chạy từ thư mục gốc. Đặt `$env:PYTHONUTF8 = "1"` trước khi chạy test Python.

## Giới hạn

- Chất lượng tìm kiếm chưa được đo bằng bộ câu hỏi có nhãn.
- Mô hình 4B vẫn có thể lọc sai.
- Kho còn nhỏ (khoảng 4.700 tài liệu), chỉ có tiêu đề và tóm tắt, không có toàn văn.

## Nguồn tham khảo

- Phần nghe và một phần mã trong `services/assistant` là của [LifeMate](https://github.com/UnternAI/ZAIC2026-LifeMate), team TrustedAI. Chi tiết ở [services/assistant/README.md](services/assistant/README.md).
- Danh sách từ tiếng Việt trong `services/search/resources` theo giấy phép kèm trong thư mục đó.
