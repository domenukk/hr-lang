/// Source location tracking for tokens and AST nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub col: usize,
    /// 0-based byte offset in the source string.
    pub start: usize,
    /// Byte length of the spanned region.
    pub len: usize,
}

impl Span {
    /// Creates a new Span.
    pub fn new(line: usize, col: usize, start: usize, len: usize) -> Self {
        Self {
            line,
            col,
            start,
            len,
        }
    }
}
