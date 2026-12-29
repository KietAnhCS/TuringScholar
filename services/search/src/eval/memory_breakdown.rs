
//! Heap use of the corpus and of the index. Exact byte counts need [`CountingAllocator`]
//! installed as the global allocator, which `bin/memory_breakdown.rs` does.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::runner::data_path;
use crate::index::{IndexBuilder, SearchIndex, VietnameseTokenizer};
use crate::storage::{DocumentStore, JsonDocumentStore};

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

/// The system allocator plus live and peak byte counters.
pub struct CountingAllocator;

impl CountingAllocator {
    fn add(size: usize) {
        let now = CURRENT.fetch_add(size, Ordering::Relaxed) + size;
        PEAK.fetch_max(now, Ordering::Relaxed);
    }
    fn sub(size: usize) {
        CURRENT.fetch_sub(size, Ordering::Relaxed);
    }
}

// SAFETY: every call is forwarded unchanged to `System`; the counters do not touch memory.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            Self::add(layout.size());
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            Self::add(layout.size());
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        Self::sub(layout.size());
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            Self::sub(layout.size());
            Self::add(new_size);
        }
        new
    }
}

fn used() -> usize {
    CURRENT.load(Ordering::Relaxed)
}

fn mb(bytes: usize) -> String {
    format!("{:10.1} MB", bytes as f64 / 1_048_576.0)
}

/// Program body; `args` are the positional arguments without the program name.
pub fn run(args: &[String]) -> crate::Result<()> {
    let corpus_path = args
        .first()
        .map_or_else(|| data_path("data/scholar/documents.json"), PathBuf::from);
    let store = JsonDocumentStore::new(&corpus_path, "corpus");
    if !store.is_available() {
        return Err(crate::Error::Other(format!(
            "Khong tim thay corpus: {}",
            corpus_path.display()
        )));
    }
    if used() == 0 {
        println!("(CountingAllocator chua duoc cai: so byte se bang 0)");
    }

    // The tokenizer (dictionary) is shared by every run; keep it out of the deltas.
    let tokenizer = Arc::new(VietnameseTokenizer::new());
    let baseline = used();
    PEAK.store(baseline, Ordering::Relaxed);

    let documents = store.load_all()?;
    let documents_cost = used().saturating_sub(baseline);
    let doc_count = documents.len();
    let body_bytes: usize = documents
        .iter()
        .filter_map(|d| d.body_text.as_ref())
        .map(String::len)
        .sum();
    let title_bytes: usize = documents.iter().map(|d| d.title.len()).sum();

    // `build` consumes the corpus, so what is left afterwards is the steady state.
    let index = IndexBuilder::new(tokenizer).build(documents);
    let steady = used().saturating_sub(baseline);
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(baseline);

    let (mut postings, mut positions) = (0usize, 0usize);
    for term in index.all_terms() {
        for posting in index.get_postings(term).iter() {
            postings += 1;
            positions += posting.positions.len();
        }
    }

    let percent = |part: usize, whole: usize| {
        if whole == 0 {
            0.0
        } else {
            100.0 * part as f64 / whole as f64
        }
    };
    println!("\n=== BO NHO THEO THANH PHAN ===");
    println!("Corpus                    : {}", corpus_path.display());
    println!("So tai lieu               : {doc_count}");
    println!("So term phan biet         : {}", index.term_count());
    println!(
        "Do dai tai lieu TB        : {:.0} token",
        index.average_doc_length()
    );
    println!();
    println!("1. Tai lieu (WebDocument) : {}", mb(documents_cost));
    println!("   trong do body_text     : {}", mb(body_bytes));
    println!("   trong do title         : {}", mb(title_bytes));
    println!(
        "2. Chi muc (con lai sau khi buong corpus) : {}  ({:.1}% so voi corpus)",
        mb(steady),
        percent(steady, documents_cost)
    );
    println!("   so posting (term,doc)  : {postings}");
    println!("   so vi tri (position)   : {positions}");
    println!(
        "   vi tri dang u32        : {}   {:5.1}%",
        mb(positions * 4),
        percent(positions * 4, steady)
    );
    println!("   {}", "-".repeat(50));
    println!("   DINH luc nap va dung chi muc : {}", mb(peak));
    if let Some(per_page) = steady.checked_div(doc_count) {
        println!(
            "Bo nho moi trang          : {:.1} KB",
            per_page as f64 / 1024.0
        );
    }
    println!("\n(kiem tra: chi muc con {} tai lieu)", index.total_docs());
    Ok(())
}
