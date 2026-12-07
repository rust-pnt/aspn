use std::fmt;
use std::path::{Path, PathBuf};

/// A problem in the ICD, with the file, definition and field it is in.
#[derive(Debug)]
#[non_exhaustive]
pub struct Error {
    pub path: Option<PathBuf>,
    pub def: Option<String>,
    pub field: Option<String>,
    pub problem: Problem,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Problem {
    /// The directory has no `types/`. `ASPN-ICD/` is a git submodule, and a
    /// clone without `--recurse-submodules` leaves it empty.
    NotAnIcd,
    Io(std::io::Error),
    /// The file is not the YAML the ICD schema describes.
    Yaml(String),
    /// The file parses, and a statement in it is one this model refuses.
    Invalid(String),
}

impl Error {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::from(Problem::Invalid(message.into()))
    }

    pub(crate) fn at(mut self, path: &Path) -> Self {
        self.path.get_or_insert_with(|| path.to_path_buf());
        self
    }

    pub(crate) fn in_def(mut self, def: &str) -> Self {
        self.def.get_or_insert_with(|| def.to_owned());
        self
    }

    pub(crate) fn in_field(mut self, field: &str) -> Self {
        self.field.get_or_insert_with(|| field.to_owned());
        self
    }
}

impl From<Problem> for Error {
    fn from(problem: Problem) -> Self {
        Self {
            path: None,
            def: None,
            field: None,
            problem,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(path) = &self.path {
            write!(f, "{}: ", path.display())?;
        }
        match (&self.def, &self.field) {
            (Some(def), Some(field)) => write!(f, "{def}.{field}: ")?,
            (Some(def), None) => write!(f, "{def}: ")?,
            (None, Some(field)) => write!(f, "{field}: ")?,
            (None, None) => {}
        }
        match &self.problem {
            Problem::NotAnIcd => {
                f.write_str("the directory has no `types/`. Run `git submodule update --init`.")
            }
            Problem::Io(e) => write!(f, "{e}"),
            Problem::Yaml(message) | Problem::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.problem {
            Problem::Io(e) => Some(e),
            _ => None,
        }
    }
}
