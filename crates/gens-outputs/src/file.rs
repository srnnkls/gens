//! Files inside the project.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use meros::Format;

/// A file inside the project, by its path relative to the root.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectFile(PathBuf);

/// A path that leads out of the project.
#[derive(Debug, thiserror::Error)]
#[error("{}: outside the project", .0.display())]
pub struct FileError(PathBuf);

impl ProjectFile {
    /// Parses a path relative to the project root.
    ///
    /// # Errors
    ///
    /// Fails for a path that leads out of the project.
    pub fn parse(path: impl Into<PathBuf>) -> Result<Self, FileError> {
        let path = path.into();
        let inside = |component: Component<'_>| match component {
            Component::Normal(_) => true,
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => false,
        };
        if path.components().all(inside) {
            Ok(Self(path))
        } else {
            Err(FileError(path))
        }
    }

    /// The project file an absolute path below `root` names.
    ///
    /// # Errors
    ///
    /// Fails for a path that does not lie below `root`.
    pub fn within(root: &Path, file: &Path) -> Result<Self, FileError> {
        let relative = file
            .strip_prefix(root)
            .map_err(|_| FileError(file.to_owned()))?;
        Self::parse(relative)
    }

    /// The path relative to the root.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// The file's absolute path below `root`.
    #[must_use]
    pub fn under(&self, root: &Path) -> PathBuf {
        root.join(&self.0)
    }
}

impl fmt::Display for ProjectFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

/// How a file gens writes values into holds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFormat {
    /// TOML.
    Toml,
    /// JSON without comments.
    Json,
    /// JSON with comments.
    Jsonc,
    /// YAML.
    Yaml,
}

/// A file gens writes no values into.
#[derive(Debug, thiserror::Error)]
#[error(
    "{0}: gens writes values into TOML, JSON and YAML; any other file is written whole, as text"
)]
pub struct NoFormat(ProjectFile);

impl DataFormat {
    /// The format of a file, by its extension.
    ///
    /// # Errors
    ///
    /// Fails for a file gens writes no values into.
    pub fn of(file: &ProjectFile) -> Result<Self, NoFormat> {
        match file.0.extension().and_then(|extension| extension.to_str()) {
            Some("toml") => Ok(Self::Toml),
            Some("json") => Ok(Self::Json),
            Some("jsonc") => Ok(Self::Jsonc),
            Some("yaml" | "yml") => Ok(Self::Yaml),
            _ => Err(NoFormat(file.clone())),
        }
    }

    /// The format meros edits the file in.
    #[must_use]
    pub fn meros(self) -> Format {
        match self {
            Self::Toml => Format::Toml,
            Self::Json | Self::Jsonc => Format::Json,
            Self::Yaml => Format::Yaml,
        }
    }

    /// Whether the file can hold comments.
    #[must_use]
    pub fn holds_comments(self) -> bool {
        match self {
            Self::Toml | Self::Jsonc | Self::Yaml => true,
            Self::Json => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_files_stay_inside_the_project() {
        assert!(ProjectFile::parse("crates/a/Cargo.toml").is_ok());
        assert!(ProjectFile::parse("../Cargo.toml").is_err());
        assert!(ProjectFile::parse("/etc/x.toml").is_err());
    }

    #[test]
    fn a_file_without_a_data_format_takes_no_values() -> Result<(), FileError> {
        let format = |file| Ok(DataFormat::of(&ProjectFile::parse(file)?));
        assert!(matches!(format("Cargo.toml")?, Ok(DataFormat::Toml)));
        assert!(matches!(format("deno.jsonc")?, Ok(DataFormat::Jsonc)));
        for file in ["README.md", "Makefile", ".toml"] {
            assert!(format(file)?.is_err(), "{file}");
        }
        Ok(())
    }
}
