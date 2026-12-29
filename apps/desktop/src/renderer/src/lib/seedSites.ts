export interface SeedSite {
  name: string
  url: string
}

export const SEED_SITES: SeedSite[] = [
  { name: 'arXiv', url: 'https://arxiv.org/list/cs/new' },
  { name: 'IEEE Xplore', url: 'https://ieeexplore.ieee.org/' },
  { name: 'ACM Library', url: 'https://dl.acm.org/' },
  { name: 'Scholar', url: 'https://scholar.google.com/' },
  { name: 'SCImago', url: 'https://www.scimagojr.com/journalrank.php' },
  { name: 'CORE', url: 'https://portal.core.edu.au/conf-ranks/' }
]
