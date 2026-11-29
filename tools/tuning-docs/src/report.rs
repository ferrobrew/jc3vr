//! What the check finds, and how it reads.

use std::fmt;

/// One thing wrong with a file, a doc, or the pairing between them.
#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    /// A struct or a field has no doc comment.
    Undocumented { file: String, at: String },
    /// A doc's first paragraph names code (a path, a link, or the crate): the register is plain
    /// and about the game.
    CodeFacing { file: String, at: String },
    /// The file's key or table has no comment.
    MissingComment { file: String, at: String },
    /// The file's comment is not the doc.
    CommentDiffers {
        file: String,
        at: String,
        expected: String,
        found: String,
    },
    /// The file's header is missing or is not the root struct's doc.
    HeaderDiffers {
        file: String,
        expected: String,
        found: String,
    },
    /// The struct has a field the file does not hold.
    MissingKey { file: String, at: String },
    /// The file holds a key no field reads.
    UnknownKey { file: String, at: String },
    /// A TOML file under `data/` that no struct is tied to.
    NoRoot { file: String },
    /// A table in the file that the walk could not match to a struct, so its keys are unchecked.
    Unwalked { file: String, at: String },
}

impl Problem {
    /// Whether `write` fixes it: a comment is regenerated, but a missing doc is not invented.
    pub fn fixable(&self) -> bool {
        matches!(
            self,
            Self::MissingComment { .. } | Self::CommentDiffers { .. } | Self::HeaderDiffers { .. }
        )
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Undocumented { file, at } => write!(f, "{file}: {at}: no doc comment"),
            Self::CodeFacing { file, at } => write!(
                f,
                "{file}: {at}: the doc's first paragraph names code; say what the value does in the game"
            ),
            Self::MissingComment { file, at } => write!(f, "{file}: {at}: no comment in the file"),
            Self::CommentDiffers {
                file,
                at,
                expected,
                found,
            } => write!(
                f,
                "{file}: {at}: the comment differs from the doc\n    doc:  {expected}\n    file: {found}"
            ),
            Self::HeaderDiffers {
                file,
                expected,
                found,
            } => write!(
                f,
                "{file}: the header differs from the root's doc\n    doc:  {expected}\n    file: {found}"
            ),
            Self::MissingKey { file, at } => {
                write!(f, "{file}: {at}: a documented field the file lacks")
            }
            Self::UnknownKey { file, at } => write!(f, "{file}: {at}: a key no field reads"),
            Self::NoRoot { file } => write!(f, "{file}: no struct reads this file"),
            Self::Unwalked { file, at } => write!(
                f,
                "{file}: {at}: a table whose struct is not in the rustdoc JSON (is its crate in scripts/tuning_docs.sh?)"
            ),
        }
    }
}

/// The problems of one run.
#[derive(Default)]
pub struct Run {
    problems: Vec<Problem>,
}

impl Run {
    pub fn problem(&mut self, problem: Problem) {
        if !self.problems.contains(&problem) {
            self.problems.push(problem);
        }
    }

    pub fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }

    pub fn print(&self) {
        for problem in &self.problems {
            eprintln!("{problem}");
        }
        if !self.problems.is_empty() {
            eprintln!(
                "\ntuning-docs: {} problems; `scripts/tuning_docs.sh write` regenerates the file comments from the docs",
                self.problems.len()
            );
        }
    }

    /// The problems a write cannot fix.
    pub fn unfixable(&self) -> Vec<&Problem> {
        self.problems.iter().filter(|p| !p.fixable()).collect()
    }
}
