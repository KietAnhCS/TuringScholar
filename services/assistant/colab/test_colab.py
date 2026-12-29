"""python -m pytest colab/test_colab.py   (in services/assistant)"""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "laptop"), str(HERE.parent)]
import du_lieu as D
import train_lora as T
from modules.agent.v9.toolcall import parse_output
from search_server import TOOLS

ROW = dict.fromkeys(D.COLUMNS, "") | {"id": "a", "group": "g", "spoken_text": "mở số hai", "correct_command": "open_result | number=2"}


def test_the_app_reads_what_the_model_learns_to_write():
    calls = D.calls("browser_control | action=new_tab >> search_on_site | site=youtube | query=nhạc nhẹ >> answer_directly")
    read, rest = parse_output(T.wanted(calls))
    assert [{"name": n, "arguments": a} for n, a in read] == calls and not rest


def test_wrong_rows_are_reported():
    assert D.problems(ROW, TOOLS) == []
    for command in ("open_result | number=hai", "open_result", "browser_control | action=fly", "delete_all", "read_page | question=gì"):
        assert D.problems(ROW | {"correct_command": command}, TOOLS), command


def test_scoring():
    want = D.calls("web_search | query=lịch diễn Hà Anh Tuấn")
    assert T.right(D.calls("web_search | query=Hà Anh Tuấn diễn ở đâu"), want, TOOLS) == (True, True)
    assert T.right(D.calls("web_search | query=giá vàng"), want, TOOLS) == (True, False)
    assert T.right([{"name": "close_tab", "arguments": {}}], D.calls("browser_control | action=close_tab"), TOOLS) == (True, True)
    assert T.right([], want, TOOLS) == (False, False)


def test_every_sample_is_in_one_part():
    rows = [ROW | {"id": str(i), "group": "ab"[i % 2]} for i in range(40)]
    parts = D.split(rows)
    assert sorted(r["id"] for p in parts.values() for r in p) == sorted(r["id"] for r in rows)
    assert D.split(rows[::-1]) == parts and all({r["group"] for r in p} == {"a", "b"} for p in parts.values())


def test_the_contest_score():
    def score(got, want):
        return round(T.zac_score(D.calls(got) if got else [], D.calls(want), TOOLS), 3)

    two = "browser_control | action=new_tab >> open_website | name=báo tuổi trẻ"
    assert score(two, two) == 1
    assert score("browser_control | action=new_tab", two) == 0  # another final state
    assert score("open_website | name=báo tuổi trẻ >> browser_control | action=new_tab", two) == 0
    assert score("browser_control | action=new_tab >> open_website | name=zalo", two) == 0.5  # free text is not in the state
    assert score("web_search | query=giá vàng", "web_search | query=giá vàng hôm nay") == 1  # token F1 0.67
    assert score("web_search | query=giá", "web_search | query=giá vàng hôm nay") == 0
    assert score("web_search | query=giá vàng >> web_search | query=giá vàng", "web_search | query=giá vàng") == 0.667
    assert score("search_on_site | site=bing | query=a", "web_search | query=a") == 0  # refused by the schema
    assert score("", "answer_directly") == score("answer_directly", "answer_directly") == 1
    assert score("web_search | query=a", "answer_directly") == 0
