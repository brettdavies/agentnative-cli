use thiserror::Error;

#[derive(Error, Debug)]
pub enum AppError {
    #[error("project detection failed: {0}")]
    ProjectDetection(#[from] anyhow::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("HOME environment variable is not set")]
    MissingHome,

    #[error("destination exists as a regular file: {path}")]
    DestIsFile { path: std::path::PathBuf },

    #[error("destination directory is not empty: {path}")]
    DestNotEmpty { path: std::path::PathBuf },

    #[error(
        "could not read the destination {path}, so it was left unchanged: {source}; once {path} can be read, run the command again"
    )]
    DestReadFailed {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl AppError {
    /// The path the failed operation was reading, for the variants that name
    /// one.
    pub fn path(&self) -> Option<&std::path::Path> {
        match self {
            AppError::DestIsFile { path }
            | AppError::DestNotEmpty { path }
            | AppError::DestReadFailed { path, .. } => Some(path),
            AppError::ProjectDetection(_) | AppError::Io(_) | AppError::MissingHome => None,
        }
    }
}
