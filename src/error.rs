use alloc::{format, string::String, vec::Vec};
use core::fmt;

use crate::{colored::Colorize, span::Span};

/// Categories of errors in HR-Lang, each with its own emoji flair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// Lexer errors (tokenization failures)
    Lex,
    /// Parser errors (syntax failures)
    Parse,
    /// Type checker errors
    Type,
    /// Consent checker (ownership/borrowing) errors
    Consent,
    /// Runtime errors (interpreter)
    Runtime,
    /// I/O errors
    Io,
}

impl ErrorKind {
    /// Returns the emoji prefix for this error category.
    pub fn emoji(&self) -> &'static str {
        match self {
            ErrorKind::Lex => "🗿",
            ErrorKind::Parse => "💀",
            ErrorKind::Type => "🔥",
            ErrorKind::Consent => "🚫",
            ErrorKind::Runtime => "💥",
            ErrorKind::Io => "📁",
        }
    }

    /// Returns the human-readable label for this error category.
    pub fn label(&self) -> &'static str {
        match self {
            ErrorKind::Lex => "LexError",
            ErrorKind::Parse => "ParseError",
            ErrorKind::Type => "TypeError",
            ErrorKind::Consent => "ConsentViolation",
            ErrorKind::Runtime => "RuntimeError",
            ErrorKind::Io => "IOError",
        }
    }

    /// Returns a sassy sub-message for this error category.
    pub fn vibe_check(&self) -> &'static str {
        match self {
            ErrorKind::Lex => "Complaint #7241: Your code doesn't even tokenize. This is giving... keyboard smash energy. Did you fall asleep on the keys? No cap, even a cat walking across a keyboard produces more valid syntax. 💅",
            ErrorKind::Parse => "Complaint #3892: The parser literally threw up and left. Your syntax is so cursed it gave the AST an existential crisis. We're not mad, just deeply, deeply dang. 🚨",
            ErrorKind::Type => "Complaint #5517: You tried to mix types that clearly have nothing in common. This is like putting pineapple on pizza. The best thing ever. But the compiler disagrees. 🍕",
            ErrorKind::Consent => "Complaint #9001: OVER NINE THOUSAND on the violation scale. Someone touched a variable without consent. AGAIN. The borrow checker is literally shaking rn. This is why we can't have nice things, bestie. 😨",
            ErrorKind::Runtime => "Complaint #4206: Your code just face-planted at runtime. 'It compiled tho' is NOT a personality trait. The stack trace has been forwarded to everyone you've ever respected. 📦",
            ErrorKind::Io => "Complaint #1337: The file system just ghosted you harder than your last situationship. It's not responding to your calls. Maybe try being less needy? ¯\\_(ツ)_/¯",
        }
    }

    /// Returns the department that "filed" this complaint.
    pub fn hr_department(&self) -> &'static str {
        match self {
            ErrorKind::Lex => "Bureau of Unreadable Nonsense",
            ErrorKind::Parse => "Dept. of 'Did You Even Try?'",
            ErrorKind::Type => "The Vibes Verification Squad",
            ErrorKind::Consent => "Consent & Boundaries Division (they're tired)",
            ErrorKind::Runtime => "Dept. of 'It Worked On My Machine'",
            ErrorKind::Io => "Ghost Protocol Affairs",
        }
    }
}

/// The unified error type for all of HR-Lang.
#[derive(Debug, Clone)]
pub struct HrError {
    pub kind: ErrorKind,
    pub message: String,
    pub span: Option<Span>,
    pub hint: Option<String>,
}

impl HrError {
    /// Creates a new HrError with the given kind, message, and optional span.
    pub fn new(kind: ErrorKind, message: impl Into<String>, span: Option<Span>) -> Self {
        Self {
            kind,
            message: message.into(),
            span,
            hint: None,
        }
    }

    /// Attaches a hint to this error.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Creates a lex error at the given span.
    pub fn lex(message: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::Lex, message, Some(span))
    }
}

impl fmt::Display for HrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {}",
            self.kind.emoji(),
            self.kind.label().red().bold(),
            self.message
        )?;
        if let Some(ref span) = self.span {
            write!(f, " {}", format!("[at {}:{}]", span.line, span.col).cyan())?;
        }
        if let Some(ref hint) = self.hint {
            write!(f, "\n   {} {hint}", "💡 Hint:".yellow().bold())?;
        }
        write!(
            f,
            "\n   {} {}",
            "📋 Filed by:".dimmed(),
            self.kind.hr_department().dimmed()
        )?;
        write!(f, "\n   🔮 Vibe: {}", self.kind.vibe_check())?;
        Ok(())
    }
}

#[cfg(all(feature = "std", not(target_os = "none")))]
extern crate std;

#[cfg(all(feature = "std", not(target_os = "none")))]
impl std::error::Error for HrError {}

/// Result type used throughout HR-Lang. Carries a Vec of errors
/// to support multi-error reporting.
pub type HrResult<T> = Result<T, Vec<HrError>>;
