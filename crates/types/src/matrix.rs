use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// A square matrix in row-major order, with an order known at run time.
///
/// The ICD writes a covariance as `float64[num_meas, num_meas]`, and every
/// array of two dimensions in it is square.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SquareMatrix<T> {
    dim: usize,
    data: Box<[T]>,
}

/// Row-major data that is not a square matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotSquare {
    pub len: usize,
    /// The order the caller gave, where it gave one.
    pub dim: Option<usize>,
}

impl fmt::Display for NotSquare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.dim {
            Some(dim) => write!(
                f,
                "the data has {} elements and a matrix of order {dim} has {dim}×{dim}. Give \
                 that count.",
                self.len
            ),
            None => write!(
                f,
                "the data has {} elements, which is not a square number. Give the square of \
                 the order.",
                self.len
            ),
        }
    }
}

impl core::error::Error for NotSquare {}

impl<T> SquareMatrix<T> {
    /// The order is the square root of the length.
    pub fn from_row_major(data: impl Into<Box<[T]>>) -> Result<Self, NotSquare> {
        let data = data.into();
        let len = data.len();
        let dim = len.isqrt();
        if dim * dim != len {
            return Err(NotSquare { len, dim: None });
        }
        Ok(Self { dim, data })
    }

    /// `data` has `dim * dim` elements.
    pub fn with_dim(dim: usize, data: impl Into<Box<[T]>>) -> Result<Self, NotSquare> {
        let data = data.into();
        if dim.checked_mul(dim) != Some(data.len()) {
            return Err(NotSquare {
                len: data.len(),
                dim: Some(dim),
            });
        }
        Ok(Self { dim, data })
    }

    /// The order: the count of rows.
    #[inline]
    pub fn dim(&self) -> usize {
        self.dim
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.dim == 0
    }

    /// Row-major.
    #[inline]
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.data
    }

    #[inline]
    pub fn get(&self, row: usize, col: usize) -> Option<&T> {
        if row < self.dim && col < self.dim {
            self.data.get(row * self.dim + col)
        } else {
            None
        }
    }

    #[inline]
    pub fn get_mut(&mut self, row: usize, col: usize) -> Option<&mut T> {
        if row < self.dim && col < self.dim {
            self.data.get_mut(row * self.dim + col)
        } else {
            None
        }
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[T]> {
        self.data.chunks_exact(self.dim.max(1))
    }

    pub fn diagonal(&self) -> impl Iterator<Item = &T> {
        let dim = self.dim;
        (0..dim).map(move |i| &self.data[i * dim + i])
    }

    pub fn into_inner(self) -> Box<[T]> {
        self.data
    }
}

impl<T: PartialEq> SquareMatrix<T> {
    pub fn is_symmetric(&self) -> bool {
        for row in 0..self.dim {
            for col in (row + 1)..self.dim {
                if self.data[row * self.dim + col] != self.data[col * self.dim + row] {
                    return false;
                }
            }
        }
        true
    }
}

impl<T: Clone + Default> SquareMatrix<T> {
    /// A `dim`×`dim` matrix of `T::default()`.
    ///
    /// # Panics
    ///
    /// Where `dim * dim` is past `usize`.
    pub fn zeros(dim: usize) -> Self {
        let len = dim
            .checked_mul(dim)
            .expect("a square matrix dimension whose square is representable");
        Self {
            dim,
            data: vec![T::default(); len].into_boxed_slice(),
        }
    }

    /// `diagonal` on the diagonal and `T::default()` off it: a covariance with
    /// no correlation.
    ///
    /// # Panics
    ///
    /// Where the square of the length is past `usize`.
    pub fn from_diagonal(diagonal: &[T]) -> Self {
        let n = diagonal.len();
        let mut matrix = Self::zeros(n);
        for (i, value) in diagonal.iter().enumerate() {
            matrix.data[i * n + i] = value.clone();
        }
        matrix
    }
}

/// A fixed `[[T; N]; N]` of the ICD as a matrix of order `N`, so one function
/// reads a covariance of either kind.
impl<T, const N: usize> From<[[T; N]; N]> for SquareMatrix<T> {
    fn from(rows: [[T; N]; N]) -> Self {
        Self {
            dim: N,
            data: rows.into_iter().flatten().collect(),
        }
    }
}

impl<T> Default for SquareMatrix<T> {
    fn default() -> Self {
        Self {
            dim: 0,
            data: Vec::new().into_boxed_slice(),
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for SquareMatrix<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.rows()).finish()
    }
}

impl<T> core::ops::Index<(usize, usize)> for SquareMatrix<T> {
    type Output = T;

    fn index(&self, (row, col): (usize, usize)) -> &T {
        self.get(row, col).expect("index out of bounds")
    }
}

impl<T> core::ops::IndexMut<(usize, usize)> for SquareMatrix<T> {
    fn index_mut(&mut self, (row, col): (usize, usize)) -> &mut T {
        self.get_mut(row, col).expect("index out of bounds")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_dimension() {
        let m = SquareMatrix::from_row_major(vec![1, 2, 3, 4]).unwrap();
        assert_eq!(m.dim(), 2);
        assert_eq!(m[(0, 1)], 2);
        assert_eq!(m[(1, 0)], 3);
    }

    #[test]
    fn rejects_non_square() {
        assert_eq!(
            SquareMatrix::from_row_major(vec![1, 2, 3]),
            Err(NotSquare { len: 3, dim: None })
        );
    }

    #[test]
    fn explicit_dim_is_checked() {
        assert!(SquareMatrix::with_dim(2, vec![1, 2, 3, 4]).is_ok());
        assert!(SquareMatrix::with_dim(3, vec![1, 2, 3, 4]).is_err());
    }

    #[test]
    fn empty_is_square() {
        let m: SquareMatrix<f64> = SquareMatrix::from_row_major(vec![]).unwrap();
        assert_eq!(m.dim(), 0);
        assert!(m.is_empty());
    }

    /// The square of 2^32 wraps to zero in 64 bits, which is the length of
    /// empty data.
    #[test]
    fn a_dimension_whose_square_overflows_is_not_a_matrix() {
        let dim = 1usize << 32;
        assert_eq!(
            SquareMatrix::<f64>::with_dim(dim, Vec::new()),
            Err(NotSquare {
                len: 0,
                dim: Some(dim)
            })
        );
        assert!(SquareMatrix::<f64>::with_dim(usize::MAX, Vec::new()).is_err());
    }

    #[test]
    fn a_fixed_array_is_a_matrix_of_its_order() {
        let m = SquareMatrix::from([[1, 2], [3, 4]]);
        assert_eq!(m.dim(), 2);
        assert_eq!(m.as_slice(), [1, 2, 3, 4]);
    }

    #[test]
    fn the_rows_are_top_to_bottom() {
        let m = SquareMatrix::from([[1, 2], [3, 4]]);
        let rows: Vec<&[i32]> = m.rows().collect();
        assert_eq!(rows, [[1, 2], [3, 4]]);
        assert_eq!(SquareMatrix::<i32>::zeros(0).rows().len(), 0);
    }

    #[test]
    fn an_error_gives_the_count_to_give() {
        use alloc::string::ToString;
        let error = SquareMatrix::with_dim(3, vec![1, 2, 3, 4]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "the data has 4 elements and a matrix of order 3 has 3×3. Give that count."
        );
    }

    #[test]
    fn out_of_range_access_is_none() {
        let m = SquareMatrix::from_row_major(vec![1, 2, 3, 4]).unwrap();
        assert_eq!(m.get(2, 0), None);
        assert_eq!(m.get(0, 2), None);
    }

    #[test]
    fn a_diagonal_matrix_has_its_values_on_the_diagonal() {
        let m = SquareMatrix::from_diagonal(&[1, 2, 3]);
        assert_eq!(m.dim(), 3);
        assert_eq!(m[(0, 0)], 1);
        assert_eq!(m[(1, 1)], 2);
        assert_eq!(m[(2, 2)], 3);
        assert_eq!(m[(0, 1)], 0);
        assert_eq!(m[(2, 0)], 0);
    }

    #[test]
    fn the_diagonal_reads_top_left_to_bottom_right() {
        let m = SquareMatrix::from_row_major(vec![1, 2, 3, 4, 5, 6, 7, 8, 9]).unwrap();
        let diagonal: Vec<i32> = m.diagonal().copied().collect();
        assert_eq!(diagonal, vec![1, 5, 9]);
    }

    #[test]
    fn symmetry_follows_the_off_diagonal_pairs() {
        let symmetric = SquareMatrix::from_row_major(vec![1, 2, 3, 2, 4, 5, 3, 5, 6]).unwrap();
        assert!(symmetric.is_symmetric());
        let asymmetric = SquareMatrix::from_row_major(vec![1, 2, 3, 9, 4, 5, 3, 5, 6]).unwrap();
        assert!(!asymmetric.is_symmetric());
    }
}
