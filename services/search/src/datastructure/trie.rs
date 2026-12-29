//! Character trie for autocomplete over UTF-16 units, with a display string per key.

use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

use unicode_normalization::UnicodeNormalization;

use super::min_heap::top_k;

#[derive(Default)]
struct TrieNode {
    /// Insertion order.
    children: Vec<(u16, TrieNode)>,
    index: HashMap<u16, usize>,
    is_end_of_word: bool,
    frequency: i32,
    display: Option<String>,
}

impl TrieNode {
    fn child(&self, unit: u16) -> Option<&TrieNode> {
        self.index.get(&unit).map(|&i| &self.children[i].1)
    }

    /// Children in Java `HashMap<Character, _>` iteration order (decides ties).
    fn java_order(&self) -> Vec<&(u16, TrieNode)> {
        let mut capacity = 16usize;
        while self.children.len() > capacity * 3 / 4 {
            capacity *= 2;
        }
        let mut out: Vec<_> = self.children.iter().collect();
        out.sort_by_key(|(unit, _)| *unit as usize & (capacity - 1));
        out
    }
}

impl Drop for TrieNode {
    // Iterative: learned queries can be very long.
    fn drop(&mut self) {
        let mut stack = std::mem::take(&mut self.children);
        while let Some((_, mut node)) = stack.pop() {
            stack.append(&mut node.children);
        }
    }
}

pub struct Trie {
    root: RwLock<TrieNode>,
}

fn units(s: &str) -> Vec<u16> {
    s.nfc().collect::<String>().encode_utf16().collect()
}

impl Trie {
    pub fn new() -> Self {
        Self { root: RwLock::new(TrieNode::default()) }
    }

    pub fn clear(&self) {
        *self.root.write().unwrap_or_else(PoisonError::into_inner) = TrieNode::default();
    }

    pub fn insert(&self, word: &str) {
        self.insert_with(word, Some(word), 1);
    }

    /// Frequency accumulates; `display` is overwritten (`None` shows the key).
    pub fn insert_with(&self, key: &str, display: Option<&str>, frequency: i32) {
        let key = units(key);
        if key.is_empty() || frequency <= 0 {
            return;
        }
        let mut root = self.root.write().unwrap_or_else(PoisonError::into_inner);
        let mut node = &mut *root;
        for unit in key {
            let i = match node.index.get(&unit) {
                Some(&i) => i,
                None => {
                    node.children.push((unit, TrieNode::default()));
                    node.index.insert(unit, node.children.len() - 1);
                    node.children.len() - 1
                }
            };
            node = &mut node.children[i].1;
        }
        node.is_end_of_word = true;
        node.frequency = node.frequency.wrapping_add(frequency);
        node.display = display.map(|d| d.nfc().collect());
    }

    pub fn search(&self, word: &str) -> bool {
        let key = units(word);
        if key.is_empty() {
            return false;
        }
        let root = self.root.read().unwrap_or_else(PoisonError::into_inner);
        find(&root, &key).is_some_and(|n| n.is_end_of_word)
    }

    pub fn starts_with(&self, prefix: &str) -> bool {
        let key = units(prefix);
        let root = self.root.read().unwrap_or_else(PoisonError::into_inner);
        if key.is_empty() {
            return !root.children.is_empty();
        }
        find(&root, &key).is_some()
    }

    pub fn get_suggestions(&self, prefix: &str, limit: usize) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        let prefix = units(prefix);
        let found = {
            let root = self.root.read().unwrap_or_else(PoisonError::into_inner);
            let Some(start) = find(&root, &prefix) else {
                return Vec::new();
            };
            collect(start, prefix)
        };
        // Merge duplicate display strings: max frequency, first position.
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut merged: Vec<(String, i32)> = Vec::new();
        for (word, frequency) in found {
            match seen.get(&word) {
                Some(&i) => merged[i].1 = merged[i].1.max(frequency),
                None => {
                    seen.insert(word.clone(), merged.len());
                    merged.push((word, frequency));
                }
            }
        }
        top_k(merged, limit, |a, b| a.1.cmp(&b.1)).into_iter().map(|(w, _)| w).collect()
    }
}

impl Default for Trie {
    fn default() -> Self {
        Self::new()
    }
}

fn find<'a>(root: &'a TrieNode, key: &[u16]) -> Option<&'a TrieNode> {
    key.iter().try_fold(root, |node, &u| node.child(u))
}

/// Pre-order DFS with an explicit stack.
fn collect(start: &TrieNode, mut path: Vec<u16>) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    let base = path.len();
    // (depth below start, unit leading here, node)
    let mut stack: Vec<(usize, Option<u16>, &TrieNode)> = vec![(0, None, start)];
    while let Some((depth, unit, node)) = stack.pop() {
        if let Some(u) = unit {
            path.truncate(base + depth - 1);
            path.push(u);
        }
        if node.is_end_of_word {
            let word = node.display.clone().unwrap_or_else(|| String::from_utf16_lossy(&path));
            out.push((word, node.frequency));
        }
        for (u, child) in node.java_order().into_iter().rev() {
            stack.push((depth + 1, Some(*u), child));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_and_prefix() {
        let t = Trie::new();
        assert!(!t.starts_with("") && !t.search(""));
        t.insert("công nghệ");
        assert!(t.search("công nghệ") && !t.search("công") && t.starts_with("công") && t.starts_with(""));
        assert!(t.search("co\u{0302}ng nghệ"));
        t.clear();
        assert!(!t.search("công nghệ"));
    }

    #[test]
    fn frequency_display_and_dedupe() {
        let t = Trie::new();
        t.insert_with("máy tính", Some("máy tính"), 3);
        t.insert_with("may tinh", Some("máy tính"), 5);
        t.insert_with("mèo", None, 4);
        t.insert_with("bỏ", None, 0);
        assert_eq!(t.get_suggestions("m", 10), ["máy tính", "mèo"]);
        t.insert_with("mèo", None, 4);
        assert_eq!(t.get_suggestions("m", 1), ["mèo"]);
        assert!(t.get_suggestions("m", 0).is_empty() && t.get_suggestions("x", 5).is_empty());
        assert_eq!(t.get_suggestions("", 10).len(), 2);
    }

    #[test]
    fn very_long_key() {
        let t = Trie::new();
        let key = "a".repeat(200_000);
        t.insert(&key);
        assert_eq!(t.get_suggestions("a", 1), [key]);
    }
}
