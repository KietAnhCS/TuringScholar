//! Trie over syllables; all edges live in one open-addressing table.

use std::collections::HashMap;

pub const ROOT: u32 = 0;
const MAX_LOAD: f64 = 0.55;

pub struct SyllableTrie {
    weight: Vec<f64>,
    node_count: u32,
    /// `parent << 32 | syllable_id`; 0 marks an empty slot.
    edge_key: Vec<u64>,
    edge_value: Vec<u32>,
    edge_count: usize,
    syllable_ids: HashMap<String, u32>,
}

impl SyllableTrie {
    pub fn new() -> Self {
        Self::with_expected_edges(1 << 12)
    }

    pub fn with_expected_edges(expected_edges: usize) -> Self {
        let size = ((expected_edges as f64 / MAX_LOAD) as usize + 1).next_power_of_two().max(16);
        Self {
            weight: vec![0.0; (expected_edges / 2).max(16)],
            node_count: 1,
            edge_key: vec![0; size],
            edge_value: vec![0; size],
            edge_count: 0,
            syllable_ids: HashMap::new(),
        }
    }

    /// Returns the id of `syllable`, assigning one (from 1) if new.
    pub fn intern(&mut self, syllable: &str) -> u32 {
        if let Some(&id) = self.syllable_ids.get(syllable) {
            return id;
        }
        let id = self.syllable_ids.len() as u32 + 1;
        self.syllable_ids.insert(syllable.to_owned(), id);
        id
    }

    pub fn id_of(&self, syllable: &str) -> Option<u32> {
        self.syllable_ids.get(syllable).copied()
    }

    /// The terminal weight only ever grows; a weight <= 0 creates nodes but no word.
    pub fn insert<S: AsRef<str>>(&mut self, syllables: &[S], word_weight: f64) {
        if syllables.is_empty() {
            return;
        }
        let mut node = ROOT;
        for s in syllables {
            let id = self.intern(s.as_ref());
            node = match self.child(node, id) {
                Some(next) => next,
                None => self.add_child(node, id),
            };
        }
        let w = &mut self.weight[node as usize];
        if word_weight > *w {
            *w = word_weight;
        }
    }

    pub fn root(&self) -> u32 {
        ROOT
    }

    pub fn child(&self, node: u32, syllable_id: u32) -> Option<u32> {
        let key = edge(node, syllable_id);
        let slot = self.probe(key);
        (self.edge_key[slot] == key).then(|| self.edge_value[slot])
    }

    pub fn weight_at(&self, node: u32) -> f64 {
        self.weight[node as usize]
    }

    pub fn is_word(&self, node: u32) -> bool {
        self.weight_at(node) > 0.0
    }

    pub fn syllable_count(&self) -> usize {
        self.syllable_ids.len()
    }

    /// Includes the root.
    pub fn node_count(&self) -> usize {
        self.node_count as usize
    }

    pub fn edge_count(&self) -> usize {
        self.edge_count
    }

    pub fn approximate_bytes(&self) -> u64 {
        (self.edge_key.len() * 8 + self.edge_value.len() * 4 + self.weight.len() * 8) as u64
    }

    /// Slot holding `key`, or the empty slot where it belongs.
    fn probe(&self, key: u64) -> usize {
        let mask = self.edge_key.len() - 1;
        let mut slot = mix(key) as u32 as usize & mask;
        while self.edge_key[slot] != 0 && self.edge_key[slot] != key {
            slot = (slot + 1) & mask;
        }
        slot
    }

    fn put_edge(&mut self, key: u64, child: u32) {
        let slot = self.probe(key);
        self.edge_key[slot] = key;
        self.edge_value[slot] = child;
    }

    fn add_child(&mut self, node: u32, syllable_id: u32) -> u32 {
        let child = self.node_count;
        self.node_count += 1;
        if child as usize == self.weight.len() {
            self.weight.resize(self.weight.len() * 2, 0.0);
        }
        self.put_edge(edge(node, syllable_id), child);
        self.edge_count += 1;
        if self.edge_count > (self.edge_key.len() as f64 * MAX_LOAD) as usize {
            self.grow();
        }
        child
    }

    fn grow(&mut self) {
        let size = self.edge_key.len() * 2;
        let keys = std::mem::replace(&mut self.edge_key, vec![0; size]);
        let values = std::mem::replace(&mut self.edge_value, vec![0; size]);
        for (key, value) in keys.into_iter().zip(values) {
            if key != 0 {
                self.put_edge(key, value);
            }
        }
    }
}

impl Default for SyllableTrie {
    fn default() -> Self {
        Self::new()
    }
}

fn edge(parent: u32, syllable_id: u32) -> u64 {
    (parent as u64) << 32 | syllable_id as u64
}

fn mix(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(t: &SyllableTrie, path: &[&str]) -> Option<u32> {
        path.iter().try_fold(ROOT, |n, s| t.child(n, t.id_of(s)?))
    }

    #[test]
    fn words_prefixes_and_weights() {
        let mut t = SyllableTrie::new();
        t.insert(&["máy", "tính"], 2.0);
        t.insert::<&str>(&[], 9.0);
        assert!(!t.is_word(walk(&t, &["máy"]).unwrap()));
        let n = walk(&t, &["máy", "tính"]).unwrap();
        t.insert(&["máy", "tính"], 1.0);
        assert_eq!(t.weight_at(n), 2.0);
        t.insert(&["máy", "tính"], 3.0);
        assert_eq!(t.weight_at(n), 3.0);
        assert_eq!((t.node_count(), t.edge_count(), t.syllable_count()), (3, 2, 2));
        assert_eq!(t.id_of("lạ"), None);
        assert_eq!(walk(&t, &["tính"]), None);
    }

    #[test]
    fn survives_growth() {
        let mut t = SyllableTrie::with_expected_edges(1);
        for i in 0..2000 {
            t.insert(&[format!("a{}", i % 50), format!("b{i}")], 1.0);
        }
        for i in 0..2000 {
            let (a, b) = (format!("a{}", i % 50), format!("b{i}"));
            assert!(t.is_word(walk(&t, &[&a, &b]).unwrap()));
        }
        assert_eq!(t.edge_count(), 2050);
        assert!(t.approximate_bytes() > 0);
    }
}
