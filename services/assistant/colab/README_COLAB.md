# Train trên Google Colab

Dạy trợ lý trình duyệt (Qwen3.5-4B, dữ liệu tự viết). Giải thích đầy đủ ở [tài liệu dự án](../../../docs/TuringScholar.pdf).

- **Từ máy này:** `chay_colab.ps1 -Thu` để thử 2 bước, bỏ `-Thu` để train thật. Cần tài khoản Google và công cụ của Google:

      python -m venv %USERPROFILE%\colab-venv
      %USERPROFILE%\colab-venv\Scripts\pip install google-colab-cli

- **Trên trang Colab:** mở `train_trinh_duyet.ipynb`, chọn GPU T4, chạy từng ô.
