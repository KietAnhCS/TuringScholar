//! Sparse matrix: per-row lists while building, CSR after `freeze`. `set` appends (additive).

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SparseMatrixError {
    #[error("matrix is frozen")]
    Frozen,
    #[error("index ({row}, {col}) out of bounds")]
    OutOfBounds { row: usize, col: usize },
    #[error("vector length {got}, expected {expected}")]
    VectorLength { expected: usize, got: usize },
}

enum Storage {
    Building(Vec<Vec<(u32, f64)>>),
    Csr { values: Vec<f64>, col_idx: Vec<u32>, row_ptr: Vec<u32> },
}

pub struct SparseMatrix {
    rows: usize,
    cols: usize,
    storage: Storage,
}

impl SparseMatrix {
    pub fn new(rows: usize, cols: usize) -> Self {
        Self { rows, cols, storage: Storage::Building(vec![Vec::new(); rows]) }
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn is_frozen(&self) -> bool {
        matches!(self.storage, Storage::Csr { .. })
    }

    pub fn set(&mut self, row: usize, col: usize, value: f64) -> Result<(), SparseMatrixError> {
        let (rows, cols) = (self.rows, self.cols);
        let Storage::Building(lists) = &mut self.storage else {
            return Err(SparseMatrixError::Frozen);
        };
        if row >= rows || col >= cols {
            return Err(SparseMatrixError::OutOfBounds { row, col });
        }
        lists[row].push((col as u32, value));
        Ok(())
    }

    pub fn freeze(&mut self) -> &mut Self {
        if let Storage::Building(lists) = &self.storage {
            let nnz = lists.iter().map(Vec::len).sum();
            let mut values = Vec::with_capacity(nnz);
            let mut col_idx = Vec::with_capacity(nnz);
            let mut row_ptr = Vec::with_capacity(self.rows + 1);
            row_ptr.push(0);
            for list in lists {
                for &(col, value) in list {
                    col_idx.push(col);
                    values.push(value);
                }
                row_ptr.push(values.len() as u32);
            }
            self.storage = Storage::Csr { values, col_idx, row_ptr };
        }
        self
    }

    /// Each row is summed in insertion order.
    pub fn multiply(&self, vector: &[f64]) -> Result<Vec<f64>, SparseMatrixError> {
        if vector.len() != self.cols {
            return Err(SparseMatrixError::VectorLength { expected: self.cols, got: vector.len() });
        }
        Ok(match &self.storage {
            Storage::Building(lists) => lists
                .iter()
                .map(|row| row.iter().fold(0.0, |sum, &(c, v)| sum + v * vector[c as usize]))
                .collect(),
            Storage::Csr { values, col_idx, row_ptr } => row_ptr
                .windows(2)
                .map(|w| {
                    (w[0] as usize..w[1] as usize)
                        .fold(0.0, |sum, k| sum + values[k] * vector[col_idx[k] as usize])
                })
                .collect(),
        })
    }

    pub fn nnz(&self) -> usize {
        match &self.storage {
            Storage::Building(lists) => lists.iter().map(Vec::len).sum(),
            Storage::Csr { values, .. } => values.len(),
        }
    }

    pub fn density(&self) -> f64 {
        let cells = self.rows as f64 * self.cols as f64;
        if cells == 0.0 { 0.0 } else { self.nnz() as f64 / cells }
    }

    pub fn estimated_bytes(&self) -> u64 {
        let (nnz, rows) = (self.nnz() as u64, self.rows as u64);
        if self.is_frozen() { nnz * 12 + (rows + 1) * 4 } else { nnz * 32 + rows * 40 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiply_is_same_before_and_after_freeze() {
        let mut m = SparseMatrix::new(3, 2);
        m.set(0, 1, 2.0).unwrap();
        m.set(0, 1, 3.0).unwrap();
        m.set(2, 0, 4.0).unwrap();
        let v = [10.0, 1.0];
        let before = m.multiply(&v).unwrap();
        m.freeze().freeze();
        assert_eq!(before, m.multiply(&v).unwrap());
        assert_eq!(before, [5.0, 0.0, 40.0]);
        assert_eq!((m.nnz(), m.density(), m.estimated_bytes()), (3, 0.5, 52));
    }

    #[test]
    fn errors() {
        let mut m = SparseMatrix::new(2, 2);
        assert!(m.set(2, 0, 1.0).is_err() && m.set(0, 2, 1.0).is_err());
        assert!(m.multiply(&[1.0]).is_err());
        m.freeze();
        assert_eq!(m.set(0, 0, 1.0), Err(SparseMatrixError::Frozen));
        assert_eq!(SparseMatrix::new(0, 0).density(), 0.0);
    }
}
