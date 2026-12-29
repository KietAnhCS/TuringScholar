from ml.scholar import build, conferences, corpus, ranking, scope
from ml.scholar.sources import acl, arxiv_oai, dblp, openalex
from ml.scholar.store import Store

WORK = {
    "doi": "https://doi.org/10.1/x", "title": "A <i>Study</i> of Things", "publication_date": "2024-03-05",
    "cited_by_count": 7, "language": "en",
    "authorships": [{"author": {"display_name": "An Nguyen"}}],
    "primary_location": {"source": {"id": "https://openalex.org/S1", "display_name": "Journal of Things",
                                    "type": "journal", "issn": ["1234-567X"]}},
    "best_oa_location": None,
    "locations": [{"pdf_url": None}, {"pdf_url": "https://example.org/a.pdf"}],
    "abstract_inverted_index": {"word": list(range(60)), "end": [60]},
}


def test_openalex_work_becomes_a_document_with_its_pdf():
    doc = openalex.from_work(WORK)
    assert doc["title"] == "A Study of Things"
    assert doc["bodyText"].endswith("end\nAn Nguyen · Journal of Things")
    assert doc["info"]["pdfUrl"] == "https://example.org/a.pdf"
    assert doc["info"]["citations"] == 7 and doc["publishedAt"] == "2024-03-05T00:00:00Z"
    assert openalex.from_work(WORK | {"abstract_inverted_index": None}) is None


def test_a_paper_listed_twice_is_kept_once_with_the_pdf_of_either():
    cited = corpus.document("https://doi.org/1", "Same Title", "x", kind="paper", citations=5)
    preprint = corpus.document("https://arxiv.org/abs/1", "Same title.", "x", kind="paper", pdf="https://arxiv.org/pdf/1")
    merged = corpus.merge([cited], [preprint])
    assert [d["url"] for d in merged] == ["https://doi.org/1"]
    assert merged[0]["info"]["pdfUrl"] == "https://arxiv.org/pdf/1" and merged[0]["docId"] == 0


def test_ranks_of_journals_and_conferences(tmp_path):
    core = tmp_path / "core.csv"
    core.write_text('1,"IEEE Conference on Computer Vision and Pattern Recognition",CVPR,ICORE2026,A*,Yes,1,,\n'
                    '2,International Conference on Small Things,SMALL,ICORE2026,C,Yes,1,,\n'
                    '3,Unranked Meeting,UM,ICORE2026,Unranked,Yes,1,,\n', encoding="utf-8")
    sjr = tmp_path / "scimagojr 2025.csv"
    sjr.write_text('"Rank";"Title";"Type";"Issn";"SJR";"SJR Best Quartile"\n'
                   '1;"Journal of Things";"journal";"1234567X, 00000000";"12,5";"Q1"\n', encoding="utf-8")
    table = ranking.Ranks()
    table.add_core(core)
    table.add_sjr(sjr)
    assert table.find("Other name", "journal", ["1234-567X"])["rank"] == "Q1"
    assert table.find("Journal of Things", "journal")["score"] == 12.5
    assert table.find("2024 IEEE/CVF Conference on Computer Vision and Pattern Recognition (CVPR)")["rank"] == "A*"
    assert table.find("Proc. Workshop (CVPR 2024)", "conference")["rank"] == "A*"
    assert table.find("Unranked Meeting", "conference") is None and table.find("arXiv") is None
    assert [v["rank"] for v in table.venues()] == ["A*", "Q1", "C"]

    docs = [corpus.document("https://doi.org/2", "P", "x", kind="paper", venue="Journal of Things")]
    docs[0]["info"]["venueType"] = "journal"
    other = corpus.document("https://doi.org/3", "Q", "x", kind="paper", venue="Nowhere")
    other["info"].update(venueType="journal", sourceId="S9")
    assert table.apply(docs + [other], {"S9": 3.456}) == 1
    assert docs[0]["info"]["tier"] == 7 and docs[0]["info"]["rankBy"] == "SCImago SJR 2025"
    assert other["info"]["score"] == 3.46 and "rank" not in other["info"]


def test_scope_keeps_it_construction_with_ai_and_ai_for_other_fields():
    assert scope.group("A faster sorting algorithm", "", computer_science=True) == scope.IT
    assert scope.group("Deep learning for crack detection in concrete bridges", "", False) == scope.BUILDING
    assert scope.group("Machine learning predicts disease in patients", "", False) == scope.CROSS
    assert scope.group("Concrete strength after curing", "A laboratory study.", False) is None
    assert scope.group("Neural architecture search", "", True) == scope.IT


def test_conference_list_reads_dates_and_ranks(tmp_path):
    seed = tmp_path / "c.tsv"
    seed.write_text('name\trank\tplace\tdeadline\tdates\tlink\n'
                    'SIGIR 2027 (SIGIR 2027)\tA*\tSan Jose\t"22 January 2026\n21 January 2027"\tJuly 2027\thttps://a.org\n'
                    'ICIIT 2027\tACM\tHCMC\t10/01/2026\t04-07/03/2027\thttps://b.org\n'
                    'A Workshop (AMI-PAKDD 2026)\t"A (Workshop)"\tHK\t\t9 June 2026\thttps://c.org\n', encoding="utf-8")
    sigir, iciit, workshop = conferences.load(seed)
    assert (sigir["acronym"], sigir["rank"], sigir["deadline"]) == ("SIGIR", "A*", "2027-01-21")
    assert iciit["checkDeadline"] and iciit["rank"] == ""
    assert workshop["rank"] == "" and workshop["deadline"] == ""
    assert [str(d) for d in conferences.dates_in("15th January, 2027 or Nov 17, 2026, 28/02/2027")] == [
        "2026-11-17", "2027-01-15", "2027-02-28"]
    assert conferences.rank_of("Scopus (LNAI Rank B)") == "B" and conferences.rank_of("Scopus - C Springer") == "C"


def test_dblp_record_of_a_listed_venue_only():
    venues = conferences.booktitles(conferences.load())
    record = ('<inproceedings mdate="2025-01-01" key="conf/sigir/X25"><author>An Nguyen 0001</author>'
              '<title>Retrieval with <i>care</i>.</title><year>2025</year><booktitle>SIGIR</booktitle>'
              '<ee>https://doi.org/10.1145/1</ee></inproceedings>')
    doc = dblp.parse(record, venues, 2021)
    assert doc["title"] == "Retrieval with care" and doc["info"]["authors"] == ["An Nguyen"]
    assert doc["info"]["venue"] == "SIGIR" and doc["info"]["venueType"] == "conference"
    assert dblp.parse(record.replace(">SIGIR<", ">Elsewhere<"), venues, 2021) is None
    assert dblp.parse(record, venues, 2026) is None
    journal = record.replace("inproceedings", "article").replace("<booktitle>SIGIR</booktitle>", "<journal>Autom. Constr.</journal>")
    assert dblp.parse(journal, venues, 2021)["info"]["venue"] == "Automation in Construction"


def test_acl_entry_has_abstract_pdf_and_main_track_venue():
    entry = ('inproceedings{x,\n    title = "{BERT} and m\\\'{e}thod",\n    author = "Le, An  and\n      Tran, Binh",\n'
             '    booktitle = "Proceedings of the 63rd Annual Meeting",\n    year = "2025",\n'
             '    url = "https://aclanthology.org/2025.acl-long.7/",\n    abstract = "We study it."\n}\n')
    doc = acl.parse(entry, 2019)
    assert doc["title"] == "BERT and method" and doc["info"]["authors"] == ["An Le", "Binh Tran"]
    assert doc["info"]["venue"] == "ACL" and doc["info"]["pdfUrl"] == "https://aclanthology.org/2025.acl-long.7.pdf"
    findings = acl.parse(entry.replace("2025.acl-long.7", "2025.findings-acl.7"), 2019)
    assert findings["info"]["coreLookup"] is False


def test_accepted_venue_is_read_from_arxiv_comments_but_not_workshops():
    table = ranking.Ranks()
    table.acronyms = {"cvpr": {"rank": "A*"}}
    assert arxiv_oai.accepted_at("12 pages. Accepted at CVPR 2026.", "") == "CVPR 2026"
    assert build.accepted_venue("CVPR 2026", table, {"CVPR"}) == ("CVPR", "conference")
    assert build.accepted_venue("CVPR 2026 Workshop on X", table, {"CVPR"}) is None
    assert build.accepted_venue("IEEE Transactions on Knowledge and Data Engineering, 2025", table, set()) == (
        "IEEE Transactions on Knowledge and Data Engineering", "journal")


def test_build_merges_copies_ranks_them_and_keeps_within_the_limit(tmp_path):
    store = Store(tmp_path / "raw")
    abstract = "We use deep learning to study retrieval. " * 10
    preprint = corpus.document("https://arxiv.org/abs/1", "Dense retrieval for long documents", abstract, kind="paper",
                               venue="arXiv", pdf="https://arxiv.org/pdf/1", published="2025-01-01T00:00:00Z")
    proceedings = corpus.document("https://doi.org/9", "Dense Retrieval for Long Documents.", "t", kind="paper",
                                  venue="SIGIR", published="2025-01-01T00:00:00Z")
    proceedings["info"]["venueType"] = "conference"
    store.add("arxiv", [preprint])
    store.add("dblp", [proceedings])
    table = ranking.Ranks()
    table.acronyms = {"sigir": {"rank": "A*", "rankBy": "CORE"}}
    table.conferences = {"x": {"rank": "A*", "rankBy": "CORE", "name": "X", "acronym": "SIGIR"}}
    out = tmp_path / "corpus" / "documents.json"
    build.build(store, limit=1000, out=out, log=lambda *_: None, table=table, scores=lambda docs, **_: {})
    papers = [d for d in corpus.load(out) if d["info"]["kind"] == "paper"]
    assert len(papers) == 1 and papers[0]["url"] == "https://doi.org/9"
    info = papers[0]["info"]
    assert info["rank"] == "A*" and info["pdfUrl"] == "https://arxiv.org/pdf/1"
    assert "deep learning" in papers[0]["bodyText"]
    assert corpus.load(out.with_name("conferences.json"))[0]["name"]
