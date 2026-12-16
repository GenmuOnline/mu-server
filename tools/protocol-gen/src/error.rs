use std::fmt;

/// What is wrong, and in which file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub file: String,
    pub text: String,
}

impl Problem {
    pub fn new(file: &str, text: impl Into<String>) -> Problem {
        Problem {
            file: file.to_owned(),
            text: text.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.file, self.text)
    }
}

impl std::error::Error for Problem {}
