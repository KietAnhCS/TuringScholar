"""What belongs in the corpus: information technology, construction with AI, and AI applied to other fields.
The only place that decides it, whatever the source."""
from __future__ import annotations

import re

IT, BUILDING, CROSS = "cntt", "xaydung-ai", "lien-nganh"
LABELS = {IT: "Công nghệ thông tin", BUILDING: "Xây dựng + AI", CROSS: "AI liên ngành"}

AI = re.compile(
    r"\b(?:artificial intelligence|machine learning|deep learning|neural net\w*|computer vision|language models?|"
    r"LLMs?|reinforcement learning|transformer[s]?|data[- ]driven|data mining|knowledge graph|expert system|"
    r"fuzzy|genetic algorithm|support vector|random forest|convolutional|object detection|segmentation|"
    r"natural language processing|predictive model\w*|intelligent)\b", re.I)
COMPUTING = re.compile(r"\b(?:algorithm\w*|software|computing|computational|internet of things|IoT|digital twin|"
                       r"BIM|building information model\w*|simulation|sensor network|cloud|blockchain|robot\w*)\b", re.I)
BUILD = re.compile(
    r"\b(?:construction (?:site|industry|project|worker|management|safety|material|engineering|equipment|sector)s?|"
    r"building information model\w*|BIM|civil engineering|structural (?:health|engineering|damage|analysis)|"
    r"concrete|tunnel(?:l?ing| boring)?|bridge (?:inspection|deck|structure)s?|geotechnic\w*|pavement|seismic|"
    r"smart buildings?|built environment|HVAC|crack (?:detection|segmentation)|architectural design|urban planning)\b")
OTHER_FIELD = re.compile(
    r"\b(?:medical|clinical|diseases?|patients?|health ?care|cancer|agricultur\w+|crops?|climate|environmental|"
    r"energy|power grids?|materials science|manufacturing|industrial|transportation|traffic|education\w*|financ\w+|"
    r"econom\w+|legal|biolog\w+|protein|drug|chemistry|physics|geoscience|remote sensing|marine|forest)\b", re.I)


def group(title: str, abstract: str, computer_science: bool) -> str | None:
    """The group of a paper, or None when it is out of scope. `computer_science`: the source already says it is an
    IT venue or category; anything else has to show in its own words that it uses AI or computing."""
    text = f"{title}. {abstract}"
    uses_ai = bool(AI.search(text))
    if (uses_ai or computer_science or COMPUTING.search(text)) and BUILD.search(text):
        return BUILDING
    if uses_ai and OTHER_FIELD.search(text):
        return CROSS
    if computer_science:
        return IT
    return CROSS if uses_ai else None
