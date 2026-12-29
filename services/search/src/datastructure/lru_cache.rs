//! Thread-safe LRU cache: hash map plus an index-linked list over an arena.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("capacity must be positive")]
pub struct ZeroCapacity;

const NIL: usize = usize::MAX;

struct Node<K, V> {
    key: K,
    value: V,
    prev: usize,
    next: usize,
}

struct Inner<K, V> {
    map: HashMap<K, usize>,
    nodes: Vec<Node<K, V>>,
    head: usize,
    tail: usize,
    capacity: usize,
}

impl<K, V> Inner<K, V> {
    fn unlink(&mut self, i: usize) {
        let (prev, next) = (self.nodes[i].prev, self.nodes[i].next);
        match prev {
            NIL => self.head = next,
            p => self.nodes[p].next = next,
        }
        match next {
            NIL => self.tail = prev,
            n => self.nodes[n].prev = prev,
        }
    }

    fn push_front(&mut self, i: usize) {
        self.nodes[i].prev = NIL;
        self.nodes[i].next = self.head;
        match self.head {
            NIL => self.tail = i,
            h => self.nodes[h].prev = i,
        }
        self.head = i;
    }

    fn touch(&mut self, i: usize) {
        if self.head != i {
            self.unlink(i);
            self.push_front(i);
        }
    }
}

pub struct LruCache<K, V> {
    inner: Mutex<Inner<K, V>>,
}

impl<K: Hash + Eq + Clone, V: Clone> LruCache<K, V> {
    pub fn new(capacity: usize) -> Result<Self, ZeroCapacity> {
        if capacity == 0 {
            return Err(ZeroCapacity);
        }
        let inner = Inner { map: HashMap::new(), nodes: Vec::new(), head: NIL, tail: NIL, capacity };
        Ok(Self { inner: Mutex::new(inner) })
    }

    fn lock(&self) -> MutexGuard<'_, Inner<K, V>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A hit makes the entry most recently used.
    pub fn get<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let mut c = self.lock();
        let i = *c.map.get(key)?;
        c.touch(i);
        Some(c.nodes[i].value.clone())
    }

    pub fn put(&self, key: K, value: V) {
        let mut c = self.lock();
        if let Some(&i) = c.map.get(&key) {
            c.nodes[i].value = value;
            c.touch(i);
            return;
        }
        let i = if c.nodes.len() < c.capacity {
            c.nodes.push(Node { key: key.clone(), value, prev: NIL, next: NIL });
            c.nodes.len() - 1
        } else {
            // Full: reuse the least recently used slot.
            let i = c.tail;
            c.unlink(i);
            let old = std::mem::replace(&mut c.nodes[i].key, key.clone());
            c.map.remove(&old);
            c.nodes[i].value = value;
            i
        };
        c.map.insert(key, i);
        c.push_front(i);
    }

    pub fn len(&self) -> usize {
        self.lock().map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Does not affect recency.
    pub fn contains_key<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.lock().map.contains_key(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recently_used() {
        assert!(LruCache::<i32, i32>::new(0).is_err());
        let c = LruCache::new(2).unwrap();
        c.put("a".to_string(), 1);
        c.put("b".to_string(), 2);
        assert_eq!(c.get("a"), Some(1));
        c.put("c".to_string(), 3);
        assert_eq!(c.get("b"), None);
        assert!(c.contains_key("a"));
        // contains_key did not refresh "a", so "a" goes next.
        c.put("d".to_string(), 4);
        assert!(!c.contains_key("a"));
        c.put("c".to_string(), 30);
        assert_eq!((c.get("c"), c.len()), (Some(30), 2));
    }

    #[test]
    fn capacity_one() {
        let c = LruCache::new(1).unwrap();
        assert!(c.is_empty());
        c.put(1, 1);
        c.put(2, 2);
        assert_eq!((c.get(&1), c.get(&2)), (None, Some(2)));
    }

    #[test]
    fn concurrent_access() {
        let c = LruCache::new(50).unwrap();
        std::thread::scope(|s| {
            for t in 0..8 {
                let c = &c;
                s.spawn(move || {
                    for i in 0..500 {
                        c.put(t * 1000 + i, i);
                        c.get(&(t * 1000 + i / 2));
                    }
                });
            }
        });
        assert_eq!(c.len(), 50);
    }
}
