"""TuringScholar's crawler: papers, journals and conferences in IT, construction with AI, and AI
applied to other fields.

    sources/  one module per source (DBLP, ACL Anthology, arXiv, OpenAlex, conference sites)
    crawl.py  runs them side by side into store.py, resumable
    build.py  scope.py -> one copy of each paper -> ranking.py -> the corpus the search engine reads
"""
