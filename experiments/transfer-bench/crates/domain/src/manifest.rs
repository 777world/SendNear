//! File-transfer rules, independent of JSON, networking and storage.
use std::fmt;

pub const MAX_FILES: usize = 128;
pub const MAX_FILE: u64 = 64 * 1024 * 1024 * 1024;
pub const MAX_TOTAL: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManifestError {
    InvalidPath,
    DuplicatePath,
    CaseCollision,
    FileFolderConflict,
    InvalidCount,
    InvalidSize,
    SizeOverflow,
    BatchLimit,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "invalid relative file path",
            Self::DuplicatePath => "duplicate file path",
            Self::CaseCollision => "case-insensitive folder path collision",
            Self::FileFolderConflict => "a file conflicts with a folder path",
            Self::InvalidCount => "invalid file count",
            Self::InvalidSize => "invalid file size",
            Self::SizeOverflow => "size overflow",
            Self::BatchLimit => "batch exceeds the 64 GiB transfer safety ceiling",
        })
    }
}

impl std::error::Error for ManifestError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    pub name: String,
    pub size: u64,
    pub hash: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    files: Vec<ManifestEntry>,
    total: u64,
}

impl Manifest {
    pub fn new(files: Vec<ManifestEntry>) -> Result<Self, ManifestError> {
        validate_count(files.len())?;
        validate_relative_paths(files.iter().map(|entry| entry.name.as_str()))?;
        let mut total = 0;
        for file in &files {
            total = add_size(total, file.size)?;
        }
        Ok(Self { files, total })
    }

    pub fn files(&self) -> &[ManifestEntry] {
        &self.files
    }

    pub fn into_files(self) -> Vec<ManifestEntry> {
        self.files
    }

    pub fn total(&self) -> u64 {
        self.total
    }
}

pub fn validate_count(count: usize) -> Result<(), ManifestError> {
    if (1..=MAX_FILES).contains(&count) {
        Ok(())
    } else {
        Err(ManifestError::InvalidCount)
    }
}

pub fn add_size(total: u64, size: u64) -> Result<u64, ManifestError> {
    if size > MAX_FILE {
        return Err(ManifestError::InvalidSize);
    }
    let next = total.checked_add(size).ok_or(ManifestError::SizeOverflow)?;
    if next > MAX_TOTAL {
        return Err(ManifestError::BatchLimit);
    }
    Ok(next)
}

pub fn valid_name(n: &str) -> bool {
    if n.is_empty()
        || n.len() > 180
        || n == "."
        || n == ".."
        || n.ends_with(['.', ' '])
        || n.chars().any(|c| {
            c.is_control()
                || "/\\:<>|\"?*".contains(c)
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return false;
    }
    let stem = n
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "COM¹"
            | "COM²"
            | "COM³"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
            | "LPT¹"
            | "LPT²"
            | "LPT³"
    )
}
pub fn valid_relative_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 512
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
    {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() <= 16 && parts.iter().all(|part| valid_name(part))
}
pub fn validate_relative_paths<'a>(
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(), ManifestError> {
    let mut full = std::collections::HashSet::new();
    let mut prefixes = std::collections::HashMap::<String, String>::new();
    for name in names {
        if !valid_relative_path(name) {
            return Err(ManifestError::InvalidPath);
        }
        let folded = name.to_lowercase();
        if !full.insert(folded) {
            return Err(ManifestError::DuplicatePath);
        }
        let mut original_prefix = String::new();
        let mut folded_prefix = String::new();
        for (index, component) in name.split('/').enumerate() {
            if index > 0 {
                original_prefix.push('/');
                folded_prefix.push('/');
            }
            original_prefix.push_str(component);
            folded_prefix.push_str(&component.to_lowercase());
            if let Some(existing) = prefixes.get(&folded_prefix) {
                if existing != &original_prefix {
                    return Err(ManifestError::CaseCollision);
                }
            } else {
                prefixes.insert(folded_prefix.clone(), original_prefix.clone());
            }
        }
    }
    for path in &full {
        let parts: Vec<&str> = path.split('/').collect();
        let mut prefix = String::new();
        for component in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(component);
            if full.contains(&prefix) {
                return Err(ManifestError::FileFolderConflict);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, size: u64) -> ManifestEntry {
        ManifestEntry {
            name: name.into(),
            size,
            hash: [0; 32],
        }
    }

    #[test]
    fn validates_count_and_size_boundaries() {
        assert_eq!(Manifest::new(vec![]), Err(ManifestError::InvalidCount));
        let files = (0..MAX_FILES + 1)
            .map(|i| entry(&format!("{i}.txt"), 0))
            .collect();
        assert_eq!(Manifest::new(files), Err(ManifestError::InvalidCount));
        assert_eq!(
            Manifest::new(vec![entry("big", MAX_FILE)]).unwrap().total(),
            MAX_FILE
        );
        assert_eq!(
            Manifest::new(vec![entry("big", MAX_FILE + 1)]),
            Err(ManifestError::InvalidSize)
        );
        assert_eq!(
            Manifest::new(vec![entry("a", MAX_TOTAL), entry("b", 1)]),
            Err(ManifestError::BatchLimit)
        );
        assert_eq!(add_size(u64::MAX, 1), Err(ManifestError::SizeOverflow));
    }

    #[test]
    fn reports_structured_path_errors() {
        assert_eq!(
            validate_relative_paths(["../escape"]),
            Err(ManifestError::InvalidPath)
        );
        assert_eq!(
            validate_relative_paths(["A.txt", "a.txt"]),
            Err(ManifestError::DuplicatePath)
        );
        assert_eq!(
            validate_relative_paths(["A/x", "a/y"]),
            Err(ManifestError::CaseCollision)
        );
        assert_eq!(
            validate_relative_paths(["folder", "folder/x"]),
            Err(ManifestError::FileFolderConflict)
        );
        assert!(validate_relative_paths(["folder/x", "folder/y"]).is_ok());
    }
}
