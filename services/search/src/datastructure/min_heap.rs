//! Binary min-heap with a custom comparator. Tie order matches the Java implementation.

use std::cmp::Ordering;

pub struct MinHeap<T, C = fn(&T, &T) -> Ordering>
where
    C: Fn(&T, &T) -> Ordering,
{
    heap: Vec<T>,
    cmp: C,
}

impl<T, C: Fn(&T, &T) -> Ordering> MinHeap<T, C> {
    pub fn new(cmp: C) -> Self {
        Self { heap: Vec::new(), cmp }
    }

    /// Floyd heapify, O(n).
    pub fn from_vec(items: Vec<T>, cmp: C) -> Self {
        let mut h = Self { heap: items, cmp };
        for i in (0..h.heap.len() / 2).rev() {
            h.sift_down(i);
        }
        h
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    pub fn peek(&self) -> Option<&T> {
        self.heap.first()
    }

    pub fn insert(&mut self, item: T) {
        self.heap.push(item);
        self.sift_up(self.heap.len() - 1);
    }

    pub fn extract_min(&mut self) -> Option<T> {
        if self.heap.is_empty() {
            return None;
        }
        let min = self.heap.swap_remove(0);
        if !self.heap.is_empty() {
            self.sift_down(0);
        }
        Some(min)
    }

    fn sift_up(&mut self, mut i: usize) {
        while i > 0 {
            let parent = (i - 1) / 2;
            if (self.cmp)(&self.heap[i], &self.heap[parent]) != Ordering::Less {
                break;
            }
            self.heap.swap(i, parent);
            i = parent;
        }
    }

    fn sift_down(&mut self, mut i: usize) {
        let len = self.heap.len();
        while i < len / 2 {
            let mut child = 2 * i + 1;
            if child + 1 < len && (self.cmp)(&self.heap[child + 1], &self.heap[child]) == Ordering::Less {
                child += 1;
            }
            if (self.cmp)(&self.heap[child], &self.heap[i]) != Ordering::Less {
                break;
            }
            self.heap.swap(i, child);
            i = child;
        }
    }
}

/// The `k` largest items by `cmp`, in descending order.
pub fn top_k<T, I, C>(items: I, k: usize, cmp: C) -> Vec<T>
where
    I: IntoIterator<Item = T>,
    C: Fn(&T, &T) -> Ordering,
{
    if k == 0 {
        return Vec::new();
    }
    let mut items = items.into_iter();
    let first: Vec<T> = items.by_ref().take(k).collect();
    let mut heap = MinHeap::from_vec(first, cmp);
    for item in items {
        if heap.peek().is_some_and(|min| (heap.cmp)(&item, min) == Ordering::Greater) {
            heap.extract_min();
            heap.insert(item);
        }
    }
    let mut out = Vec::with_capacity(heap.len());
    while let Some(x) = heap.extract_min() {
        out.push(x);
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java_random::JavaRandom;

    #[test]
    fn heap_order_and_empty() {
        let mut h = MinHeap::new(i32::cmp);
        assert!(h.is_empty() && h.peek().is_none() && h.extract_min().is_none());
        for x in [5, 1, 4, 1, 3] {
            h.insert(x);
        }
        assert_eq!((h.len(), h.peek()), (5, Some(&1)));
        let out: Vec<_> = std::iter::from_fn(|| h.extract_min()).collect();
        assert_eq!(out, [1, 1, 3, 4, 5]);
    }

    #[test]
    fn heapify_and_top_k_agree_with_sorting() {
        let mut rng = JavaRandom::new(1);
        let data: Vec<i32> = (0..500).map(|_| rng.next_int(100)).collect();
        let mut sorted = data.clone();
        sorted.sort();
        let mut h = MinHeap::from_vec(data.clone(), i32::cmp);
        assert_eq!(std::iter::from_fn(|| h.extract_min()).collect::<Vec<_>>(), sorted);
        sorted.reverse();
        for k in [0, 1, 7, 500, 10_000] {
            assert_eq!(top_k(data.iter().copied(), k, i32::cmp), sorted[..k.min(500)]);
        }
        assert!(MinHeap::from_vec(Vec::<i32>::new(), i32::cmp).is_empty());
    }
}
