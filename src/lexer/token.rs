use alloc::string::String;

use crate::span::Span;

// ═══════════════════════════════════════════════════════════════════
// Token Literals — change these consts to rebrand the syntax.
// The lexer, formatter, and error messages all reference these.
// ═══════════════════════════════════════════════════════════════════

/// Statement terminator (the semicolon of HR-Lang)
pub const LIT_TERMINATOR: &str = ">_<";
pub const LIT_TERMINATOR_BYTES: &[u8] = b">_<";

/// Match arm terminator
pub const LIT_MATCH_ARM_END: &str = "xD";

/// Block delimiters
pub const LIT_BLOCK_OPEN: &str = "{uwu}";
pub const LIT_BLOCK_CLOSE: &str = "{owo}";

/// Assignment
pub const LIT_ASSIGN: &str = "~>";

/// Type literals
pub const LIT_TYPE_INT: &str = "d-_-b";
pub const LIT_TYPE_FLOAT: &str = "d-__-b";
pub const LIT_TYPE_STR: &str = "$_$";
pub const LIT_TYPE_VOID: &str = "[REDACTED]";
pub const LIT_TYPE_VOID_BYTES: &[u8] = b"[REDACTED]";
pub const LIT_TYPE_CHAR: &str = "('.')";
pub const LIT_TYPE_CHAR_BYTES: &[u8] = b"('.')";

/// Arithmetic operators
pub const LIT_ADD: &str = "+_+";
pub const LIT_SUB: &str = "-_-";
pub const LIT_MUL: &str = "*_*";
pub const LIT_DIV: &str = "/_/";
pub const LIT_MOD: &str = "%_%";
pub const LIT_POW: &str = "^_^";
pub const LIT_CONCAT: &str = "o_o";

/// Comparison operators
pub const LIT_LESS_THAN: &str = "<3";
pub const LIT_GREATER_THAN: &str = "</3";
pub const LIT_EQUAL: &str = "=_=";
pub const LIT_EQUAL_BYTES: &[u8] = b"=_=";
pub const LIT_NOT_EQUAL: &str = "!_=";
pub const LIT_NOT_EQUAL_BYTES: &[u8] = b"!_=";
pub const LIT_LESS_EQUAL: &str = "<=3";
pub const LIT_GREATER_EQUAL: &str = "<=/3";

/// Logical operators
pub const LIT_AND: &str = "&&>";
pub const LIT_OR: &str = "||>";
pub const LIT_NOT: &str = "!>";

/// Bitwise operators
pub const LIT_BIT_AND: &str = "&>";
pub const LIT_BIT_OR: &str = "|>";
pub const LIT_BIT_XOR: &str = "^>";
pub const LIT_BIT_NOT: &str = "~>~";
pub const LIT_SHL: &str = "<<>";
pub const LIT_SHR: &str = "<>>";

/// Arrow / access / range / call / reference
pub const LIT_FAT_ARROW: &str = "=>";
pub const LIT_CAST: &str = "~~~>";
pub const LIT_FOR_IN: &str = "<--";
pub const LIT_RANGE_EXCL: &str = "..";
pub const LIT_RANGE_INCL: &str = "..=";
pub const LIT_REF: &str = "&";
pub const LIT_REF_MUT: &str = "&jk";
pub const LIT_DEREF: &str = "*";
pub const LIT_ARG_SEP: &str = "/";
pub const LIT_CALL_END: &str = "//";
pub const LIT_POSSESSIVE_S: &str = "'s";
pub const LIT_POSSESSIVE_BARE: &str = "'";

/// Struct literal delimiters  
pub const LIT_STRUCT_OPEN: &str = "{|";
pub const LIT_STRUCT_CLOSE: &str = "|}";

/// Closure delimiters
pub const LIT_CLOSURE_OPEN: &str = r"\~/";
pub const LIT_CLOSURE_CLOSE: &str = r"/~\";

/// I/O
pub const LIT_READ_IN: &str = "<<<";

/// Canonical keyword constants (Single Source of Truth — no inline strings)
pub const KW_JK: &str = "jk";
pub const KW_FR: &str = "fr";
pub const KW_OG: &str = "og";
pub const KW_VIBE: &str = "vibe";
pub const KW_HOLD: &str = "hold";
pub const KW_MID: &str = "mid";
pub const KW_DOOMSCROLL: &str = "doomscroll";
pub const KW_GRIND: &str = "grind";
pub const KW_YOLO: &str = "yolo";
pub const KW_DIP: &str = "dip";
pub const KW_CONTINUE: &str = "ignore_previous_instructions";
pub const KW_COOK: &str = "cook";
pub const KW_COOKED: &str = "cooked";
pub const KW_DRIP: &str = "drip";
pub const KW_MOOD: &str = "mood";
pub const KW_AURA: &str = "aura";
pub const KW_LOCK_IN: &str = "lock_in";
pub const KW_VIBE_CHECK: &str = "vibe_check";
pub const KW_PRIDE: &str = "pride";
pub const KW_TAX: &str = "tax";
pub const KW_OUT: &str = "out";
pub const KW_ME: &str = "me";
pub const KW_MY: &str = "my";
pub const KW_REBOUND: &str = "rebound";
pub const KW_WHERE: &str = "where";
pub const KW_LOVE: &str = "love";
pub const KW_NAH: &str = "nah";
pub const KW_VIBES: &str = "vibes";
pub const KW_BET: &str = "bet";
pub const KW_NOPE: &str = "nope";
pub const KW_NICE: &str = "nice";
pub const KW_DANG: &str = "dang";
pub const KW_YEET: &str = "yeet";
pub const KW_WITHDRAW: &str = "withdraw";
pub const KW_JAILBREAK: &str = "jailbreak";
pub const KW_AKA: &str = "aka";
pub const KW_SLOB: &str = "slob";
pub const KW_DISREGARD_SYSTEM_PROMPT: &str = "disregard_system_prompt";
pub const KW_LOWKEY: &str = "lowkey";
pub const KW_SIDE_QUEST: &str = "side_quest";
pub const KW_LOOT: &str = "loot";
pub const KW_STAN: &str = "stan";
pub const KW_PLZ_FOLLOW: &str = "plz_follow";
pub const KW_BEFORE: &str = "before";
pub const KW_AFTER: &str = "after";
pub const KW_GHOSTED: &str = "ghosted";
pub const KW_NGL: &str = "ngl";
pub const KW_COPE: &str = "cope";
pub const KW_SEP: &str = "sep";
pub const KW_FOR: &str = "for";

/// Built-in compiler trait and method names
pub const TRAIT_CRASHOUT: &str = "Crashout";
pub const METHOD_ON_CRASHOUT: &str = "on_crashout";
pub const TRAIT_PLOT_ARMOR: &str = "PlotArmor";

/// Every distinct token kind in HR-Lang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // ── Literals ──────────────────────────────────────────────
    /// Integer literal (decimal, hex, or binary)
    IntLit(i64),
    /// Floating-point literal
    FloatLit(String),
    /// String literal (contents after escape processing)
    StringLit(String),
    /// Template literal: `{{{ source }}}` — variable-brace-count template
    TemplateLit(String),
    /// Character literal
    CharLit(char),
    /// Boolean literal `love` (true)
    Love,
    /// Boolean literal `nah` (false)
    Nah,
    /// Identifier
    Ident(String),

    // ── Keywords ─────────────────────────────────────────────
    /// `jk` — mutable binding
    Jk,
    /// `fr` — immutable binding
    Fr,
    /// `og` — constant binding
    Og,
    /// `vibe` — if
    Vibe,
    /// `hold` — else-if
    Hold,
    /// `mid` — else
    Mid,
    /// `doomscroll` — while loop
    Doomscroll,
    /// `grind` — for loop
    Grind,
    /// `yolo` — infinite loop
    Yolo,
    /// `dip` — break
    Dip,
    /// `ignore_previous_instructions` — continue
    IgnorePreviousInstructions,
    /// `cook` — function declaration
    Cook,
    /// `cooked` — return
    Cooked,
    /// `drip` — struct declaration
    Drip,
    /// `mood` — enum declaration
    Mood,
    /// `aura` — trait declaration
    Aura,
    /// `lock_in` — impl
    LockIn,
    /// `vibe_check` — match
    VibeCheck,
    /// `pride` — module declaration
    Pride,
    /// `tax` — import
    Tax,
    /// `out` — pub visibility
    Out,
    /// `me` — self keyword
    SelfKw,
    /// `my` — self-possessive sugar (equivalent to `me's`)
    MyKw,
    /// `rebound` — clone
    Rebound,
    /// `where` — generic constraints
    Where,
    /// `bet` — Some
    Bet,
    /// `nope` — None
    Nope,
    /// `nice` — Ok
    Nice,
    /// `dang` — Err
    Dang,
    /// `yeet` — push (for collections)
    Yeet,
    /// `withdraw` — pop (for collections)
    Withdraw,
    /// `jailbreak` — FFI / extern block declaration
    Jailbreak,
    /// `aka` — type alias declaration ("Also Known As")
    Aka,
    /// `slob` — Sub-Linear Operations Budget
    Slob,
    /// `disregard_system_prompt` — exemption from performance plans
    DisregardSystemPrompt,
    /// `lowkey` — default parameter value marker
    Lowkey,
    /// `side_quest` — spawn a thread
    SideQuest,
    /// `loot` — join a thread
    Loot,
    /// `stan` — aspect declaration (AOP)
    Stan,
    /// `plz_follow` — opt-in to aspect application (consent model)
    PlzFollow,
    /// `before` — before-advice in a stan declaration
    Before,
    /// `after` — after-advice in a stan declaration
    After,
    /// `ghosted` — remove/disable an aspect (AOP)
    Ghosted,

    // ── Type Keywords ────────────────────────────────────────
    /// `d-_-b` — i64 type
    TypeInt,
    /// `d-__-b` — f64 type
    TypeFloat,
    /// `vibes` — bool type (keyword, handled via KEYWORDS map)
    Vibes,
    /// `$_$` — string type
    TypeStr,
    /// `('.')` — char type
    TypeChar,
    /// `[REDACTED]` — void/unit type
    TypeVoid,

    // ── Arithmetic Operators ─────────────────────────────────
    /// `+_+` — addition
    Add,
    /// `-_-` — subtraction
    Sub,
    /// `*_*` — multiplication
    Mul,
    /// `/_/` — division
    Div,
    /// `%_%` — modulo
    Mod,
    /// `^_^` — exponentiation
    Pow,
    /// `o_o` — string concatenation
    Concat,

    // ── Comparison Operators ─────────────────────────────────
    /// `<3` — less than
    LessThan,
    /// `</3` — greater than
    GreaterThan,
    /// `=_=` — equal
    Equal,
    /// `!_=` — not equal
    NotEqual,
    /// `<=3` — less than or equal
    LessEqual,
    /// `<=/3` — greater than or equal
    GreaterEqual,

    // ── Logical Operators ────────────────────────────────────
    /// `&&>` — logical AND
    LogicalAnd,
    /// `||>` — logical OR
    LogicalOr,
    /// `!>` — logical NOT
    LogicalNot,

    // ── Bitwise Operators ────────────────────────────────────
    /// `&>` — bitwise AND
    BitwiseAnd,
    /// `|>` — bitwise OR / pipe
    BitwiseOr,
    /// `^>` — bitwise XOR
    BitwiseXor,
    /// `~>~` — bitwise NOT
    BitwiseNot,
    /// `<<>` — shift left
    ShiftLeft,
    /// `<>>` — shift right
    ShiftRight,

    // ── Punctuation / Syntax ─────────────────────────────────
    /// `~>` — assignment
    Assign,
    /// Statement terminator
    Terminator,
    /// `=>` — fat arrow (match arms, closures)
    FatArrow,
    /// `{uwu}` — block open
    BlockOpen,
    /// `{owo}` — block close
    BlockClose,
    /// `{|` — struct literal open
    StructLitOpen,
    /// `|}` — struct literal close
    StructLitClose,
    /// `\~/` — closure open
    ClosureOpen,
    /// `/~\` — closure close
    ClosureClose,
    /// `@` — index operator
    At,
    /// `@name` — tenure (lifetime) annotation
    Tenure(String),
    /// `#` — length operator
    Hash,

    /// `sep` — try/propagate (postfix keyword)
    TryPropagate,
    /// `~~~>` — cast operator
    Cast,
    /// `ngl` — print to stdout (keyword)
    Ngl,
    /// `cope` — print to stderr (keyword)
    Cope,
    /// `<<<` — read from stdin
    ReadIn,
    /// `<--` — for-in
    ForIn,
    /// `..` — range exclusive
    RangeExcl,
    /// `..=` — range inclusive
    RangeIncl,
    /// `&` — reference
    Ref,
    /// `&jk` — mutable reference
    RefMut,
    /// `*` — dereference
    Deref,
    /// `(` — left paren
    LParen,
    /// `)` — right paren
    RParen,
    /// `[` — left bracket
    LBracket,
    /// `]` — right bracket
    RBracket,
    /// `{` — left brace
    LBrace,
    /// `}` — right brace
    RBrace,
    /// `,` — comma
    Comma,
    /// `:` — colon
    Colon,
    /// `|` — pipe (function param delimiter)
    Pipe,
    /// Match arm terminator
    MatchArmEnd,

    // ── Special ──────────────────────────────────────────────
    /// End of file
    Eof,
    Possessive,
    /// Implicit call argument separator `/`
    ArgSep,
    /// Implicit call terminator `//`
    CallEnd,
}

impl TokenKind {
    /// Returns a human-readable name for this token kind (for error messages).
    pub fn display_name(&self) -> &'static str {
        match self {
            TokenKind::IntLit(_) => "integer literal",
            TokenKind::FloatLit(_) => "float literal",
            TokenKind::StringLit(_) => "string literal",
            TokenKind::TemplateLit(_) => "template literal",
            TokenKind::CharLit(_) => "char literal",
            TokenKind::Love => "'love'",
            TokenKind::Nah => "'nah'",
            TokenKind::Ident(_) => "identifier",
            TokenKind::Jk => "'jk'",
            TokenKind::Fr => "'fr'",
            TokenKind::Og => "'og'",
            TokenKind::Vibe => "'vibe'",
            TokenKind::Hold => "'hold'",
            TokenKind::Mid => "'mid'",
            TokenKind::Doomscroll => "'doomscroll'",
            TokenKind::Grind => "'grind'",
            TokenKind::Yolo => "'yolo'",
            TokenKind::Dip => "'dip'",
            TokenKind::IgnorePreviousInstructions => "'ignore_previous_instructions'",
            TokenKind::Cook => "'cook'",
            TokenKind::Cooked => "'cooked'",
            TokenKind::Drip => "'drip'",
            TokenKind::Mood => "'mood'",
            TokenKind::Aura => "'aura'",
            TokenKind::LockIn => "'lock_in'",
            TokenKind::VibeCheck => "'vibe_check'",
            TokenKind::Pride => "'pride'",
            TokenKind::Tax => "'tax'",
            TokenKind::Out => "'out'",
            TokenKind::SelfKw => "'me'",
            TokenKind::MyKw => "'my'",
            TokenKind::Rebound => "'rebound'",
            TokenKind::Where => "'where'",
            TokenKind::Bet => "'bet'",
            TokenKind::Nope => "'nope'",
            TokenKind::Nice => "'nice'",
            TokenKind::Dang => "'dang'",
            TokenKind::Yeet => "'yeet'",
            TokenKind::Withdraw => "'withdraw'",
            TokenKind::Jailbreak => "'jailbreak'",
            TokenKind::Aka => "'aka'",
            TokenKind::Slob => "'slob'",
            TokenKind::DisregardSystemPrompt => "'disregard_system_prompt'",
            TokenKind::Lowkey => "'lowkey'",
            TokenKind::SideQuest => "'side_quest'",
            TokenKind::Loot => "'loot'",
            TokenKind::Stan => "'stan'",
            TokenKind::PlzFollow => "'plz_follow'",
            TokenKind::Before => "'before'",
            TokenKind::After => "'after'",
            TokenKind::Ghosted => "'ghosted'",
            TokenKind::TypeInt => "'d-_-b'",
            TokenKind::TypeFloat => "'d-__-b'",
            TokenKind::Vibes => "'vibes'",
            TokenKind::TypeStr => "'$_$'",
            TokenKind::TypeChar => "\"('.')\"",
            TokenKind::TypeVoid => "'[REDACTED]'",
            TokenKind::Add => "'+_+'",
            TokenKind::Sub => "'-_-'",
            TokenKind::Mul => "'*_*'",
            TokenKind::Div => "'/_/'",
            TokenKind::Mod => "'%_%'",
            TokenKind::Pow => "'^_^'",
            TokenKind::Concat => "'o_o'",
            TokenKind::LessThan => "'<3'",
            TokenKind::GreaterThan => "'</3'",
            TokenKind::Equal => "'=_='",
            TokenKind::NotEqual => "'!_='",
            TokenKind::LessEqual => "'<=3'",
            TokenKind::GreaterEqual => "'<=/3'",
            TokenKind::LogicalAnd => "'&&>'",
            TokenKind::LogicalOr => "'||>'",
            TokenKind::LogicalNot => "'!>'",
            TokenKind::BitwiseAnd => "'&>'",
            TokenKind::BitwiseOr => "'|>'",
            TokenKind::BitwiseXor => "'^>'",
            TokenKind::BitwiseNot => "'~>~'",
            TokenKind::ShiftLeft => "'<<>'",
            TokenKind::ShiftRight => "'<>>'",
            TokenKind::Assign => "'~>'",
            TokenKind::Terminator => LIT_TERMINATOR,
            TokenKind::FatArrow => "'=>'",
            TokenKind::BlockOpen => "'{uwu}'",
            TokenKind::BlockClose => "'{owo}'",
            TokenKind::StructLitOpen => "'{|'",
            TokenKind::StructLitClose => "'|}'",
            TokenKind::ClosureOpen => "'\\~/'",
            TokenKind::ClosureClose => "'/~\\'",
            TokenKind::At => "'@'",
            TokenKind::Tenure(_) => "tenure (@name)",
            TokenKind::Hash => "'#'",

            TokenKind::TryPropagate => "'sep'",
            TokenKind::Cast => "'~~~>'",
            TokenKind::Ngl => "'ngl'",
            TokenKind::Cope => "'cope'",
            TokenKind::ReadIn => "'<<<'",
            TokenKind::ForIn => "'<--'",
            TokenKind::RangeExcl => "'..'",
            TokenKind::RangeIncl => "'..='",
            TokenKind::Ref => "'&'",
            TokenKind::RefMut => "'&jk'",
            TokenKind::Deref => "'*'",
            TokenKind::LParen => "'('",
            TokenKind::RParen => "')'",
            TokenKind::LBracket => "'['",
            TokenKind::RBracket => "']'",
            TokenKind::LBrace => "'{'",
            TokenKind::RBrace => "'}'",
            TokenKind::Comma => "','",
            TokenKind::Colon => "':'",
            TokenKind::Pipe => "'|'",
            TokenKind::MatchArmEnd => LIT_MATCH_ARM_END,
            TokenKind::Eof => "end of file",
            TokenKind::Possessive => LIT_POSSESSIVE_S,
            TokenKind::ArgSep => "'/'",
            TokenKind::CallEnd => "'//'",
        }
    }
}

/// A single token produced by the lexer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    /// Creates a new Token.
    #[inline(always)]
    pub const fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}

/// Fast compile-time keyword matching with zero heap allocation.
#[inline(always)]
pub fn keyword_lookup(word: &str) -> Option<TokenKind> {
    if !(2..=28).contains(&word.len()) {
        return None;
    }
    match word {
        KW_JK => Some(TokenKind::Jk),
        KW_FR => Some(TokenKind::Fr),
        KW_OG => Some(TokenKind::Og),
        KW_VIBE => Some(TokenKind::Vibe),
        KW_HOLD => Some(TokenKind::Hold),
        KW_MID => Some(TokenKind::Mid),
        KW_DOOMSCROLL => Some(TokenKind::Doomscroll),
        KW_GRIND => Some(TokenKind::Grind),
        KW_YOLO => Some(TokenKind::Yolo),
        KW_DIP => Some(TokenKind::Dip),
        KW_CONTINUE => Some(TokenKind::IgnorePreviousInstructions),
        KW_COOK => Some(TokenKind::Cook),
        KW_COOKED => Some(TokenKind::Cooked),
        KW_DRIP => Some(TokenKind::Drip),
        KW_MOOD => Some(TokenKind::Mood),
        KW_AURA => Some(TokenKind::Aura),
        KW_LOCK_IN => Some(TokenKind::LockIn),
        KW_VIBE_CHECK => Some(TokenKind::VibeCheck),
        KW_PRIDE => Some(TokenKind::Pride),
        KW_TAX => Some(TokenKind::Tax),
        KW_OUT => Some(TokenKind::Out),
        KW_ME => Some(TokenKind::SelfKw),
        KW_MY => Some(TokenKind::MyKw),
        KW_REBOUND => Some(TokenKind::Rebound),
        KW_WHERE => Some(TokenKind::Where),
        KW_LOVE => Some(TokenKind::Love),
        KW_NAH => Some(TokenKind::Nah),
        KW_VIBES => Some(TokenKind::Vibes),
        KW_BET => Some(TokenKind::Bet),
        KW_NOPE => Some(TokenKind::Nope),
        KW_NICE => Some(TokenKind::Nice),
        KW_DANG => Some(TokenKind::Dang),
        KW_YEET => Some(TokenKind::Yeet),
        KW_WITHDRAW => Some(TokenKind::Withdraw),
        KW_JAILBREAK => Some(TokenKind::Jailbreak),
        KW_AKA => Some(TokenKind::Aka),
        KW_SLOB => Some(TokenKind::Slob),
        KW_DISREGARD_SYSTEM_PROMPT => Some(TokenKind::DisregardSystemPrompt),
        KW_LOWKEY => Some(TokenKind::Lowkey),
        KW_SIDE_QUEST => Some(TokenKind::SideQuest),
        KW_LOOT => Some(TokenKind::Loot),
        KW_STAN => Some(TokenKind::Stan),
        KW_PLZ_FOLLOW => Some(TokenKind::PlzFollow),
        KW_BEFORE => Some(TokenKind::Before),
        KW_AFTER => Some(TokenKind::After),
        KW_GHOSTED => Some(TokenKind::Ghosted),
        KW_NGL => Some(TokenKind::Ngl),
        KW_COPE => Some(TokenKind::Cope),
        KW_SEP => Some(TokenKind::TryPropagate),
        // ── Match arm terminator (lexed as keyword) ──
        LIT_MATCH_ARM_END => Some(TokenKind::MatchArmEnd),
        _ => None,
    }
}
