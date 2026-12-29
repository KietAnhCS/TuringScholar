"""The conferences the team follows (data/conferences.tsv): names, ranks, deadlines, and what each is called in
DBLP, so that their papers can be collected. Also the reputable journals and flagship conferences to collect."""
from __future__ import annotations

import csv
import re
from datetime import date
from pathlib import Path

SEED = Path(__file__).resolve().parent / "data" / "conferences.tsv"
LIST_NAME = "Danh sách hội nghị"

# (pattern on the listed name, acronym, DBLP booktitles, may the acronym be looked up in CORE)
# An acronym that several conferences share (ATC, ICTA, SCI...) is not looked up.
KNOWN = [
    (r"\bAAMAS\b|Autonomous Agents", "AAMAS", ["AAMAS"], True),
    (r"\bCOLING\b", "COLING", ["COLING"], True),
    (r"Nations of the Americas|\bNAACL\b", "NAACL", ["NAACL", "NAACL-HLT"], True),
    (r"\bICOIN\b", "ICOIN", ["ICOIN"], True),
    (r"Industrial Networks and Intelligent", "INISCOM", ["INISCOM"], False),
    (r"\bACIIDS\b", "ACIIDS", ["ACIIDS"], True),
    (r"Web Search and Data Mining", "WSDM", ["WSDM"], True),
    (r"\bMLCI\b|Machine Learning and Computational Intelligence", "MLCI", [], False),
    (r"\bPAKDD\b|Pacific-Asia Conference on Knowledge Discovery", "PAKDD", ["PAKDD"], True),
    (r"Mobile Systems, Applications", "MobiSys", ["MobiSys"], True),
    (r"\bICME\b", "ICME", ["ICME"], True),
    (r"Smart Computing and Informatics", "SCI", [], False),
    (r"Frontiers of Intelligent Computing|\bFICTA\b", "FICTA", ["FICTA"], False),
    (r"Distributed Computing Systems", "ICDCS", ["ICDCS"], True),
    (r"\bICTIS\b", "ICTIS", ["ICTIS"], False),
    (r"\bICIIT\b", "ICIIT", ["ICIIT"], False),
    (r"IEA/AIE|Applications of Applied Intelligent", "IEA/AIE", ["IEA/AIE"], True),
    (r"GOODTECHS|Smart Objects and Technologies", "GOODTECHS", ["GOODTECHS"], False),
    (r"SIGMOD", "SIGMOD", ["SIGMOD Conference", "SIGMOD Conference Companion"], True),
    (r"SIGIR", "SIGIR", ["SIGIR"], True),
    (r"\bEASE\b|Evaluation and Assessment in Software", "EASE", ["EASE"], True),
    (r"Interspeech", "Interspeech", ["INTERSPEECH"], True),
    (r"\bCITA\b|Information Technology and its Applications", "CITA", ["CITA"], False),
    (r"\bICPR\b|Conference on Pattern Recognition", "ICPR", ["ICPR"], True),
    (r"Document Analysis and Recognition", "ICDAR", ["ICDAR"], True),
    (r"SMC 2027|Systems, Man, and Cybernetics", "SMC", ["SMC"], True),
    (r"\bMICCAI\b", "MICCAI", ["MICCAI"], True),
    (r"SIGGRAPH", "SIGGRAPH Asia", ["SIGGRAPH Asia"], True),
    (r"Uncertainty in Artificial Intelligence", "UAI", ["UAI"], True),
    (r"Communications and Electronics \(ICCE\)", "ICCE", ["ICCE"], False),
    (r"ECTI-CON", "ECTI-CON", ["ECTI-CON"], True),
    (r"ACM International Conference on Multimedia$", "ACM MM", ["ACM Multimedia"], True),
    (r"Multimedia Asia", "MMAsia", ["MMAsia"], True),
    (r"\bMAPR\b|Multimedia Analysis and Pattern", "MAPR", ["MAPR"], False),
    (r"\bPRICAI\b", "PRICAI", ["PRICAI"], True),
    (r"APWeb", "APWeb-WAIM", ["APWeb/WAIM"], True),
    (r"\(ATC", "ATC", [], False),
    (r"Advances in Information\s+and Communication Technology \(ICTA", "ICTA", ["ICTA"], False),
    (r"\bMIWAI\b", "MIWAI", ["MIWAI"], True),
    (r"\bACCV\b", "ACCV", ["ACCV"], True),
    (r"\bACML\b", "ACML", ["ACML"], True),
    (r"Computational Science and Network Intelligence", "CSoNet", ["CSoNet"], False),
    (r"Knowledge and Systems Engineering", "KSE", ["KSE"], True),
    (r"\bFDSE\b|Future Data and Security", "FDSE", ["FDSE"], True),
    (r"Intelligent Systems and Data Science", "ISDS", ["ISDS"], False),
    (r"\bPACLIC\b", "PACLIC", ["PACLIC"], True),
    (r"\bICDM\b", "ICDM", ["ICDM"], True),
    (r"Multimedia Modeling", "MMM", ["MMM"], True),
    (r"\bRIVF\b", "RIVF", ["RIVF"], True),
    (r"\bSOICT\b", "SOICT", ["SoICT"], True),
    (r"\bIUKM\b|Uncertainty in Knowledge Modelling", "IUKM", ["IUKM"], True),
    (r"Intelligence of Things", "ICIT", ["ICIT"], False),
    (r"Aerial Access", "IAAA", ["IAAA"], False),
    (r"Data Science, AI and Applications", "ICDSAIA", ["ICDSAIA"], False),
    (r"ACOMPA", "ACOMPA", ["ACOMPA"], True),
    (r"Communications and Networks", "AICON", ["AICON"], False),
    (r"Multi-disciplinary.*Social Networks|Multidisciplinary International Social|MISNC", "MISNC", ["MISNC"], False),
]

# Reputable venues outside the list, collected too.
FLAGSHIPS = ["CVPR", "ICCV", "ECCV", "NeurIPS", "ICML", "ICLR", "AAAI", "IJCAI", "KDD", "ACL", "EMNLP", "WWW",
             "ICSE", "CHI", "INFOCOM", "CCS", "USENIX Security Symposium"]

# DBLP's short journal name -> the full one, under which SCImago ranks it.
JOURNALS = {
    "Autom. Constr.": "Automation in Construction",
    "Comput. Aided Civ. Infrastructure Eng.": "Computer-Aided Civil and Infrastructure Engineering",
    "Adv. Eng. Informatics": "Advanced Engineering Informatics",
    "Comput. Ind.": "Computers in Industry",
    "Eng. Appl. Artif. Intell.": "Engineering Applications of Artificial Intelligence",
    "Expert Syst. Appl.": "Expert Systems with Applications",
    "Knowl. Based Syst.": "Knowledge-Based Systems",
    "Inf. Fusion": "Information Fusion",
    "Inf. Sci.": "Information Sciences",
    "Appl. Soft Comput.": "Applied Soft Computing",
    "Neural Networks": "Neural Networks",
    "Neurocomputing": "Neurocomputing",
    "Pattern Recognit.": "Pattern Recognition",
    "Artif. Intell.": "Artificial Intelligence",
    "J. Mach. Learn. Res.": "Journal of Machine Learning Research",
    "ACM Comput. Surv.": "ACM Computing Surveys",
    "IEEE Trans. Pattern Anal. Mach. Intell.": "IEEE Transactions on Pattern Analysis and Machine Intelligence",
    "IEEE Trans. Knowl. Data Eng.": "IEEE Transactions on Knowledge and Data Engineering",
    "IEEE Trans. Neural Networks Learn. Syst.": "IEEE Transactions on Neural Networks and Learning Systems",
    "IEEE Trans. Image Process.": "IEEE Transactions on Image Processing",
    "IEEE Trans. Medical Imaging": "IEEE Transactions on Medical Imaging",
    "IEEE Trans. Ind. Informatics": "IEEE Transactions on Industrial Informatics",
    "IEEE Trans. Intell. Transp. Syst.": "IEEE Transactions on Intelligent Transportation Systems",
    "IEEE Trans. Geosci. Remote. Sens.": "IEEE Transactions on Geoscience and Remote Sensing",
    "IEEE Trans. Cybern.": "IEEE Transactions on Cybernetics",
    "IEEE Trans. Software Eng.": "IEEE Transactions on Software Engineering",
    "IEEE Trans. Inf. Forensics Secur.": "IEEE Transactions on Information Forensics and Security",
    "IEEE Internet Things J.": "IEEE Internet of Things Journal",
    "Future Gener. Comput. Syst.": "Future Generation Computer Systems",
    "Comput. Electron. Agric.": "Computers and Electronics in Agriculture",
    "Comput. Biol. Medicine": "Computers in Biology and Medicine",
    "VLDB J.": "The VLDB Journal",
}

MONTHS = {name: number for number, name in enumerate(
    "jan feb mar apr may jun jul aug sep oct nov dec".split(), 1)}
DAY_MONTH = re.compile(r"(\d{1,2})(?:st|nd|rd|th)?[\s\-]+([A-Za-z]{3,9})\.?,?[\s\-]+(20\d\d)")
MONTH_DAY = re.compile(r"([A-Za-z]{3,9})\.?\s+(\d{1,2})(?:st|nd|rd|th)?,?\s+(20\d\d)")
NUMERIC = re.compile(r"\b(\d{1,2})/(\d{1,2})/(20\d\d)\b")


def dates_in(text: str) -> list[date]:
    """Every full date of a free-text cell: "15th January, 2027", "Nov 17, 2026", "28/02/2027"."""
    found = []
    parts = [(int(y), MONTHS.get(m[:3].lower()), int(d)) for d, m, y in DAY_MONTH.findall(text)]
    parts += [(int(y), MONTHS.get(m[:3].lower()), int(d)) for m, d, y in MONTH_DAY.findall(text)]
    parts += [(int(y), int(m), int(d)) for d, m, y in NUMERIC.findall(text)]
    for year, month, day in parts:
        try:
            found.append(date(year, month or 0, day))
        except ValueError:
            continue
    return sorted(found)


def rank_of(text: str) -> str:
    """The rank letter of a cell such as "Rank A (CORE)", "A*" or "Scopus (LNAI Rank B)"; "" for none."""
    if re.search(r"workshop", text, re.I):
        return ""
    found = re.search(r"(?:^|\brank\s+|\()\s*(A\*|A|B|C)(?![\w*])", " ".join(text.split()), re.I)
    if not found and re.search(r"(?:^|\s)(A\*|A|B|C)\s*(?:Springer)?$", " ".join(text.split())):
        found = re.search(r"(A\*|A|B|C)", text)
    return found[1].upper() if found else ""


def load(seed: Path = SEED) -> list[dict]:
    """One entry per conference edition, latest listing last; the same edition listed twice is kept once."""
    with seed.open(encoding="utf-8-sig", newline="") as file:
        rows = list(csv.DictReader(file, delimiter="\t"))
    entries: dict[str, dict] = {}
    for row in rows:
        row = {k: " ".join((v or "").split()) if k != "deadline" else (v or "").strip() for k, v in row.items()}
        name, link = row["name"], row["link"]
        if not name:
            continue
        acronym, booktitles, core = "", [], False
        for pattern, short, titles, lookup in KNOWN:
            if re.search(pattern, name, re.I):
                acronym, booktitles, core = short, titles, lookup
                break
        deadlines = dates_in(row["deadline"])
        years = [int(y) for y in re.findall(r"\b(20\d\d)\b", name + " " + row["dates"])]
        year = max(years, default=0)
        closing = deadlines[-1] if deadlines else None
        entry = {
            "name": name, "acronym": acronym, "year": year, "rank": rank_of(row["rank"]), "rankText": row["rank"],
            "place": row["place"], "deadline": closing.isoformat() if closing else "",
            "deadlineText": " / ".join(row["deadline"].split("\n")), "dates": row["dates"], "link": link,
            # Over a year and a half ahead of its own conference: most likely a slip of the pen.
            "checkDeadline": bool(closing and year and closing < date(year - 1, 3, 1)),
            "booktitles": booktitles, "core": core,
        }
        key = f"{(acronym or name).lower()}|{year}"
        entries[key] = entry
    return list(entries.values())


def booktitles(entries: list[dict]) -> dict[str, dict]:
    """DBLP booktitle -> what is known about that conference."""
    found = {name.lower(): {"venue": name, "core": True, "rank": ""} for name in FLAGSHIPS}
    for entry in entries:
        for title in entry["booktitles"]:
            key = title.lower()
            rank = entry["rank"] or found.get(key, {}).get("rank", "")
            found[key] = {"venue": entry["acronym"], "core": entry["core"], "rank": rank}
    return found
