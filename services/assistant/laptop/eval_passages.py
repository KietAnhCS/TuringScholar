"""Is the answer among the passages the model is given? Old selection (word overlap) against webpage.passages.

    python eval_passages.py        no model needed
"""
import sys
import time

from webpage import coverage, passages

def by_overlap(query, lines, limit=2200):
    """What passages() did before."""
    ranked = sorted(range(len(lines)), key=lambda i: (i >= 3, -sum(coverage(query, lines[i])), i))
    chosen, used = [], 0
    for i in ranked:
        if used + len(lines[i]) > limit and chosen:
            continue
        chosen.append(i)
        used += len(lines[i])
    return "\n".join(lines[i][:limit] for i in sorted(chosen))


FILLER = ["Ban tổ chức cho biết công tác chuẩn bị đã hoàn tất và người dân có thể theo dõi thông tin trên các kênh chính thức của thành phố.",
          "Nhiều người tham gia chia sẻ họ hài lòng với chất lượng phục vụ, song mong muốn có thêm chỗ để xe và khu vực nghỉ chân.",
          "Theo các chuyên gia, xu hướng này còn tiếp tục trong thời gian tới do nhu cầu của người dân tăng và nguồn cung chưa kịp đáp ứng.",
          "Đại diện đơn vị quản lý nói sẽ tiếp thu ý kiến đóng góp để điều chỉnh kế hoạch cho phù hợp với tình hình thực tế tại địa phương."]


def synthetic():
    """(question, lines, answer): long pages whose answer sits under a heading, in a table, a list or a long paragraph."""
    def page(*middle, before=14, after=8):
        fill = [f"{FILLER[i % 4]} Đây là ghi nhận thứ {i + 1} trong ngày." for i in range(before + after)]
        return ["Bài đăng ngày 20/12/2026", *fill[:before], *middle, *fill[before:]]

    prices = ["Loại vàng | Mua vào | Bán ra", "Vàng miếng SJC | 151,2 | 153,2", "Nhẫn trơn 9999 | 148,5 | 151,0", "Vàng 18K | 109,1 | 114,6"]
    long = " ".join(FILLER * 3)
    yield "Nhẫn trơn 9999 bán ra bao nhiêu?", page("Bảng giá sáng 20/12", *prices), "Nhẫn trơn 9999 | 148,5 | 151,0"
    yield "gia vang mieng sjc ban ra", page("Bảng giá sáng 20/12", *prices), "Vàng miếng SJC | 151,2 | 153,2"
    yield "Giá vé tham quan Bảo tàng Sao Biển bao nhiêu?", page("Giá vé Bảo tàng Sao Biển", "Người lớn 60.000 đồng, trẻ em dưới 6 tuổi miễn phí, sinh viên được giảm một nửa."), "60.000 đồng"
    yield "Bảo tàng Sao Biển mở cửa lúc mấy giờ?", page("Giờ mở cửa", "Từ 8 giờ đến 17 giờ 30 các ngày trong tuần, riêng thứ hai nghỉ."), "8 giờ đến 17 giờ 30"
    yield "Nộp hồ sơ xét tuyển cần giấy tờ gì?", page("Hồ sơ xét tuyển gồm:", "Bản sao học bạ", "Căn cước công dân", "Hai ảnh 3x4", "Giấy khai sinh"), "Căn cước công dân"
    yield "Cầu Hòa Lạc dài bao nhiêu mét?", page(f"{long} Cầu Hòa Lạc dài 840 mét, rộng 22 mét. {long}"), "840 mét"
    yield "Ai là kiến trúc sư của nhà hát Sông Trăng?", page("Nhà hát Sông Trăng có 1.200 chỗ ngồi.", "Công trình do kiến trúc sư Trần Văn Mẫu thiết kế và mất ba năm để hoàn thành."), "Trần Văn Mẫu"
    yield "Lễ hội hoa Đà Lạt khai mạc khi nào?", page("Lễ hội hoa Đà Lạt là sự kiện lớn của thành phố, Đà Lạt chuẩn bị lễ hội hoa từ nhiều tháng.", "Lễ khai mạc diễn ra ngày 28/12 tại quảng trường Lâm Viên."), "28/12"
    yield "Điểm chuẩn ngành Khoa học dữ liệu năm nay", page("Ngành | Điểm chuẩn | Chỉ tiêu", *[f"Ngành số {i} | {20 + i / 10} | {50 + i}" for i in range(40)], "Khoa học dữ liệu | 27,85 | 120", *[f"Ngành số {i} | {20 + i / 10} | {50 + i}" for i in range(40, 70)]), "27,85"
    yield "Vì sao cầu Mây tạm đóng?", page("Vì sao cầu Mây tạm đóng", "Hai trụ bị nứt sau trận lũ đầu tháng nên phải gia cố trước khi cho xe qua lại."), "bị nứt"


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    cases = [(q, lines, [[answer]]) for q, lines, answer in synthetic()]
    for name, cases in {"synthetic": cases}.items():
        for select in (by_overlap, passages):
            start = time.perf_counter()
            texts = [select(q, lines) for q, lines, _ in cases]
            spent = (time.perf_counter() - start) * 1000 / len(cases)
            missed = [q for (q, _, facts), t in zip(cases, texts) if not all(any(f.lower() in t.lower() for f in group) for group in facts)]
            print(f"{name:12} {select.__name__:10} {len(cases) - len(missed)}/{len(cases)}  {spent:.1f} ms  longest {max(map(len, texts))}")
            for q in missed:
                print("    missed:", q)


if __name__ == "__main__":
    main()
