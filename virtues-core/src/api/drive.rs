//! Drive API - User file storage and quota management
//!
//! Personal cloud storage for user-uploaded files (like Google Drive).
//!
//! Files are stored on the local filesystem via the `Storage` trait; metadata
//! lives in the `app_drive_files` Postgres table.
//!
//! Capacity is the box's real disk: usage reporting and free-space checks read
//! the filesystem holding the store — there are no storage tiers.

use crate::error::{Error, Result};
use crate::ids;
use crate::storage::Storage;
use crate::types::Timestamp;
use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::path::{Component, PathBuf};
use std::sync::Arc;

// =============================================================================
// Constants
// =============================================================================

/// Free space to keep untouched on the box's disk — uploads that would dip
/// into this reserve are refused (the OS and other services need headroom).
const DISK_RESERVE_BYTES: i64 = 2 * 1024 * 1024 * 1024;

/// Singleton ID for app_drive_usage table
const USAGE_SINGLETON_ID: &str = "00000000-0000-0000-0000-000000000001";

/// Virtual folder ID for the data lake
const LAKE_VIRTUAL_ID: &str = "virtual:lake";

/// Prefix for virtual lake stream folder IDs
const LAKE_STREAM_PREFIX: &str = "virtual:lake:stream:";

/// Prefix for virtual lake object IDs
const LAKE_OBJECT_PREFIX: &str = "virtual:lake:object:";

/// System folder for page-embedded media (content-addressed)
pub const MEDIA_FOLDER: &str = ".media";

/// System folder for ELT archives (future migration target)
pub const LAKE_FOLDER: &str = ".lake";

// =============================================================================
// Types
// =============================================================================

/// Drive configuration
#[derive(Clone)]
pub struct DriveConfig {
    /// Local-filesystem storage backend
    pub storage: Arc<Storage>,
}

impl std::fmt::Debug for DriveConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriveConfig")
            .field("storage", &"Storage")
            .finish()
    }
}

impl DriveConfig {
    /// Create configuration with the given storage backend
    pub fn new(storage: Arc<Storage>) -> Self {
        Self { storage }
    }

}

/// File metadata stored in database
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct DriveFile {
    pub id: String,
    pub path: String,
    pub filename: String,
    pub mime_type: Option<String>,
    pub size_bytes: i64,
    pub is_folder: bool,
    pub parent_id: Option<String>,
    pub sha256_hash: Option<String>,
    /// Universal-extraction state (agents/record/researcher.md D1):
    /// pending | extracting | done | no_text | failed | skipped
    pub extraction_status: String,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Storage usage summary with breakdown by category
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveUsage {
    /// Total bytes used (drive_bytes + data_lake_bytes)
    pub total_bytes: i64,
    /// User-uploaded files in /home/user/drive/
    pub drive_bytes: i64,
    /// ELT archives in /home/user/data-lake/
    pub data_lake_bytes: i64,
    /// Total capacity of the box's disk (the filesystem holding the store)
    pub quota_bytes: i64,
    /// Free space actually left on that disk (other data lives there too)
    pub available_bytes: i64,
    /// Number of user files
    pub file_count: i64,
    /// Number of user folders
    pub folder_count: i64,
    /// Usage percentage (total_bytes / quota_bytes * 100)
    pub usage_percent: f64,
}

/// Upload request parameters
#[derive(Debug, Deserialize)]
pub struct UploadRequest {
    /// Target folder path within drive (e.g., "documents" or "photos/vacation")
    pub path: String,
    /// Filename to use
    pub filename: String,
    /// Optional MIME type (auto-detected if not provided)
    pub mime_type: Option<String>,
}

/// Create folder request
#[derive(Debug, Deserialize)]
pub struct CreateFolderRequest {
    /// Parent path (e.g., "" for root or "documents/work")
    pub path: String,
    /// Folder name
    pub name: String,
}

/// Move/rename request
#[derive(Debug, Deserialize)]
pub struct MoveFileRequest {
    /// New path (including filename)
    pub new_path: String,
}

// =============================================================================
// Path Security
// =============================================================================

/// Validate and sanitize path to prevent traversal attacks
///
/// Ensures path:
/// - Contains no ".." components
/// - Contains no null bytes
/// - Uses forward slashes only
/// - Is relative (no absolute paths)
/// - Does not start with `.` (hidden files not allowed for user paths)
///
/// For internal system paths (like `.media/`), use `validate_system_path` instead.
pub fn validate_drive_path(path: &str) -> Result<PathBuf> {
    validate_path_internal(path, false)
}

/// Validate a system path (allows hidden folders like `.media/`)
///
/// Same validation as `validate_drive_path` but permits paths starting with `.`
/// Used internally for system folder operations.
pub fn validate_system_path(path: &str) -> Result<PathBuf> {
    validate_path_internal(path, true)
}

/// Internal path validation with configurable hidden file handling
fn validate_path_internal(path: &str, allow_hidden: bool) -> Result<PathBuf> {
    // Empty path is valid (root)
    if path.is_empty() {
        return Ok(PathBuf::new());
    }

    // Reject null bytes
    if path.contains('\0') {
        return Err(Error::InvalidInput("Path contains null bytes".into()));
    }

    // Reject absolute paths
    if path.starts_with('/') || path.starts_with('\\') {
        return Err(Error::InvalidInput("Absolute paths not allowed".into()));
    }

    // Normalize to forward slashes and remove trailing slash
    let normalized = path.replace('\\', "/").trim_end_matches('/').to_string();

    // Parse and check for traversal
    let path_buf = PathBuf::from(&normalized);
    for component in path_buf.components() {
        match component {
            Component::ParentDir => {
                return Err(Error::InvalidInput("Path traversal not allowed".into()));
            }
            Component::Normal(s) => {
                let s_str = s.to_string_lossy();
                // Check for hidden traversal attempts
                if s_str.contains("..") {
                    return Err(Error::InvalidInput("Path traversal not allowed".into()));
                }
                // Reject hidden files/folders (starting with .) unless allowed
                if !allow_hidden && s_str.starts_with('.') && s_str != "." {
                    return Err(Error::InvalidInput("Hidden files not allowed".into()));
                }
            }
            _ => {}
        }
    }

    Ok(path_buf)
}

// =============================================================================
// System Folder Detection
// =============================================================================

/// Check if a path is a system folder (starts with `.`)
/// System folders are hidden from normal drive listings but accessible internally.
pub fn is_system_path(path: &str) -> bool {
    // Check if path starts with a dot (e.g., ".media", ".lake")
    // or if any component starts with a dot (e.g., "foo/.media/bar")
    path.starts_with('.') || path.contains("/.")
}

/// Check if a path is protected from user deletion/modification
/// Protected paths include system folders like .media and .lake
pub fn is_protected_path(path: &str) -> bool {
    let normalized = path.trim_start_matches('/');
    normalized == MEDIA_FOLDER
        || normalized.starts_with(&format!("{}/", MEDIA_FOLDER))
        || normalized == LAKE_FOLDER
        || normalized.starts_with(&format!("{}/", LAKE_FOLDER))
}

/// Validate filename (no path separators, no special chars)
fn validate_filename(filename: &str) -> Result<()> {
    if filename.is_empty() {
        return Err(Error::InvalidInput("Filename cannot be empty".into()));
    }
    if filename.contains('/') || filename.contains('\\') {
        return Err(Error::InvalidInput(
            "Filename cannot contain path separators".into(),
        ));
    }
    if filename.contains('\0') {
        return Err(Error::InvalidInput("Filename contains null bytes".into()));
    }
    if filename.starts_with('.') {
        return Err(Error::InvalidInput("Hidden files not allowed".into()));
    }
    if filename.len() > 255 {
        return Err(Error::InvalidInput(
            "Filename too long (max 255 chars)".into(),
        ));
    }
    Ok(())
}

// =============================================================================
// Usage Tracking
// =============================================================================

/// Get current drive usage statistics with breakdown.
///
/// Capacity comes from the box's real disk (the filesystem holding the
/// store), not a stored quota — the `app_drive_usage.quota_bytes` column is a
/// legacy of the tier system and is no longer read.
pub async fn get_drive_usage(pool: &PgPool, config: &DriveConfig) -> Result<DriveUsage> {
    // Get drive usage from app_drive_usage table. Absent is fine: no migration
    // or seed creates the singleton row — the first file operation upserts it
    // (see update_usage_add) — so a box whose drive has never been written to
    // legitimately has no row, and its usage is zero.
    let row = sqlx::query_as::<_, (i64, i64, i64)>(
        r#"
        SELECT drive_bytes, file_count, folder_count
        FROM app_drive_usage
        WHERE id = $1
        "#,
    )
    .bind(USAGE_SINGLETON_ID)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get drive usage: {e}")))?;

    let (drive_bytes, file_count, folder_count) = row.unwrap_or((0, 0, 0));

    let (disk_total, disk_available) = config
        .storage
        .disk_stats()
        .await
        .map_err(|e| Error::Storage(format!("Failed to read disk stats: {e}")))?;
    let quota_bytes = disk_total as i64;
    let available_bytes = disk_available as i64;

    let data_lake_bytes: i64 = 0;

    let total_bytes = drive_bytes + data_lake_bytes;
    let usage_percent = if quota_bytes > 0 {
        (total_bytes as f64 / quota_bytes as f64) * 100.0
    } else {
        0.0
    };

    Ok(DriveUsage {
        total_bytes,
        drive_bytes,
        data_lake_bytes,
        quota_bytes,
        available_bytes,
        file_count,
        folder_count,
        usage_percent,
    })
}

/// Check if there's enough quota for an upload
/// Checks against unified quota (drive + data lake)
pub async fn check_quota(config: &DriveConfig, size_bytes: i64) -> Result<bool> {
    // Real free space on the box's disk, minus a reserve for the OS and other
    // services — the only quota that means anything on a self-hosted appliance.
    let (_, available) = config.storage.disk_stats().await?;
    Ok(size_bytes <= (available as i64).saturating_sub(DISK_RESERVE_BYTES))
}

/// Update usage statistics after file operation
async fn update_usage_add(pool: &PgPool, size_bytes: i64, is_folder: bool) -> Result<()> {
    let (file_delta, folder_delta): (i64, i64) = if is_folder { (0, 1) } else { (1, 0) };

    // Upsert, not UPDATE. The `app_drive_usage` singleton row is created by no
    // migration, no seed, and no other code path — so on every box this UPDATE
    // has always matched ZERO rows, and the storage meter has never counted
    // anything. It failed silently because an UPDATE that matches nothing is
    // not an error.
    //
    // Created by the first writer rather than seeded, so the row cannot go
    // missing again: a singleton whose absence silently disables a feature
    // should be born the first time that feature is used. The constant id and
    // its CHECK constraint keep it a singleton.

    sqlx::query(
        r#"
        INSERT INTO app_drive_usage (id, drive_bytes, file_count, folder_count)
        VALUES ($4, GREATEST(0, $1), GREATEST(0, $2), GREATEST(0, $3))
        ON CONFLICT (id) DO UPDATE
        SET drive_bytes = app_drive_usage.drive_bytes + $1,
            file_count = app_drive_usage.file_count + $2,
            folder_count = app_drive_usage.folder_count + $3,
            updated_at = now()
        "#,
    )
    .bind(size_bytes)
    .bind(file_delta)
    .bind(folder_delta)
    .bind(USAGE_SINGLETON_ID)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to update drive usage: {e}")))?;

    Ok(())
}

/// Remove a blob from storage.
///
/// absent-ok: a row can outlive its blob (deleted externally, or a retry
/// after a partial failure), and the goal of a delete is that the blob not
/// exist — so NotFound is success. Every other failure propagates: once the
/// DB row is gone, a swallowed delete error is an orphaned blob that nothing
/// will ever find again.
async fn remove_blob(config: &DriveConfig, path: &str) -> Result<()> {
    match config.storage.delete(path).await {
        Ok(()) => Ok(()),
        Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::Storage(format!("Failed to delete blob {path}: {e}"))),
    }
}

/// Update usage statistics after file deletion
async fn update_usage_remove(pool: &PgPool, size_bytes: i64, is_folder: bool) -> Result<()> {
    let (file_delta, folder_delta): (i64, i64) = if is_folder { (0, 1) } else { (1, 0) };

    sqlx::query(
        r#"
        UPDATE app_drive_usage
        SET drive_bytes = GREATEST(0, drive_bytes - $1),
            file_count = GREATEST(0, file_count - $2),
            folder_count = GREATEST(0, folder_count - $3),
            updated_at = now()
        WHERE id = $4
        "#,
    )
    .bind(size_bytes)
    .bind(file_delta)
    .bind(folder_delta)
    .bind(USAGE_SINGLETON_ID)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to update drive usage: {e}")))?;

    Ok(())
}

// =============================================================================
// File Operations
// =============================================================================

/// List files in a directory (empty path = root)
///
/// Filters out system folders (paths starting with `.`) from results.
/// Use `list_files_internal` for system operations that need to see hidden folders.
pub async fn list_files(pool: &PgPool, path: &str) -> Result<Vec<DriveFile>> {
    // Validate path for regular drive paths
    let validated_path = validate_drive_path(path)?;
    let path_str = validated_path.to_string_lossy().to_string();

    let files = if path_str.is_empty() {
        // Root level - files with no parent (exclude deleted and system folders)
        sqlx::query_as::<_, DriveFile>(
            r#"
            SELECT id, path, filename, mime_type, size_bytes,
                   is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
            FROM app_drive_files
            WHERE parent_id IS NULL
              AND deleted_at IS NULL
              AND filename NOT LIKE '.%'
            ORDER BY is_folder DESC, filename ASC
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to list files: {e}")))?
    } else {
        // Get parent folder ID
        let parent = sqlx::query_as::<_, (String,)>(
            r#"SELECT id FROM app_drive_files WHERE path = $1 AND is_folder = TRUE"#,
        )
        .bind(&path_str)
        .fetch_optional(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to find folder: {e}")))?;

        match parent {
            Some((parent_id,)) => sqlx::query_as::<_, DriveFile>(
                r#"
                    SELECT id, path, filename, mime_type, size_bytes,
                           is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
                    FROM app_drive_files
                    WHERE parent_id = $1
                      AND deleted_at IS NULL
                      AND filename NOT LIKE '.%'
                    ORDER BY is_folder DESC, filename ASC
                    "#,
            )
            .bind(parent_id)
            .fetch_all(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to list files: {e}")))?,
            None => {
                return Err(Error::NotFound(format!("Folder not found: {path}")));
            }
        }
    };

    Ok(files)
}

/// Check if a file ID is a virtual lake object
pub fn is_lake_object_id(file_id: &str) -> bool {
    file_id.starts_with(LAKE_OBJECT_PREFIX)
}

/// Check if a file ID is a virtual lake folder (lake root or stream folder)
pub fn is_lake_folder_id(file_id: &str) -> bool {
    file_id == LAKE_VIRTUAL_ID || file_id.starts_with(LAKE_STREAM_PREFIX)
}

/// Get file metadata by ID (includes deleted files)
///
/// Handles both regular drive files and virtual lake objects.
pub async fn get_file_metadata(pool: &PgPool, file_id: &str) -> Result<DriveFile> {
    if file_id == LAKE_VIRTUAL_ID {
        let now = Timestamp::now();
        return Ok(DriveFile {
            id: LAKE_VIRTUAL_ID.to_string(),
            path: "lake".to_string(),
            filename: "lake".to_string(),
            mime_type: None,
            size_bytes: 0,
            is_folder: true,
            parent_id: None,
            sha256_hash: None,
            extraction_status: "skipped".to_string(),
            deleted_at: None,
            created_at: now,
            updated_at: now,
        });
    }
    if let Some(stream_name) = file_id.strip_prefix(LAKE_STREAM_PREFIX) {
        return Err(Error::NotFound(format!("Stream not found: {stream_name}")));
    }
    if let Some(object_id) = file_id.strip_prefix(LAKE_OBJECT_PREFIX) {
        return Err(Error::NotFound(format!("Lake object not found: {object_id}")));
    }

    // Regular drive file
    let file = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE id = $1
        "#,
    )
    .bind(file_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get file: {e}")))?
    .ok_or_else(|| Error::NotFound(format!("File not found: {file_id}")))?;

    Ok(file)
}

/// A fully-streamed upload staged on disk (same filesystem as the store, see
/// `Storage::staging_dir`), with size and hash computed during the stream —
/// the file is never held in memory.
#[derive(Debug)]
pub struct StagedUpload {
    pub temp_path: PathBuf,
    pub size_bytes: i64,
    pub sha256: String,
}

/// Upload a file. `staged` is committed into storage by rename, not copy.
pub async fn upload_file(
    pool: &PgPool,
    config: &DriveConfig,
    request: UploadRequest,
    staged: StagedUpload,
) -> Result<DriveFile> {
    // Validate path and filename
    let validated_path = validate_drive_path(&request.path)?;
    validate_filename(&request.filename)?;

    let size_bytes = staged.size_bytes;

    // Check quota
    if !check_quota(config, size_bytes).await? {
        return Err(Error::InvalidInput(
            "Your server is out of space, so it didn't save this file. Empty the trash in Drive or \
             delete something large, then upload again."
                .into(),
        ));
    }

    // Build storage key (relative path)
    let mut file_path = if validated_path.as_os_str().is_empty() {
        PathBuf::from(&request.filename)
    } else {
        validated_path.join(&request.filename)
    };
    let mut file_path_str = file_path.to_string_lossy().to_string();
    let mut actual_filename = request.filename.clone();

    // Check if the path is taken by ANY file, including a trashed one. The
    // file id is derived from the path, so a trashed file at this path still
    // holds the primary key — uploading the same name after trashing it would
    // otherwise collide on the pkey. Renaming past trashed rows keeps the
    // upload non-destructive (the trashed file stays recoverable).
    let existing = sqlx::query_scalar::<_, String>(
        "SELECT id FROM app_drive_files WHERE path = $1",
    )
    .bind(&file_path_str)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to check existing file: {e}")))?;

    // Auto-rename if conflict exists
    if existing.is_some() {
        file_path_str = get_unique_path(pool, &file_path_str).await?;
        file_path = PathBuf::from(&file_path_str);
        actual_filename = file_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(request.filename.clone());
    }

    let hash = staged.sha256;

    config
        .storage
        .upload_from_file(&file_path_str, &staged.temp_path)
        .await
        .map_err(|e| Error::Storage(format!("Failed to upload file: {e}")))?;

    // Get or create parent folder record
    let parent_id = if validated_path.as_os_str().is_empty() {
        None
    } else {
        let parent_path = validated_path.to_string_lossy().to_string();
        get_or_create_folder_record(pool, &parent_path).await?
    };

    // Determine MIME type. A filename-based guess beats an absent, empty, or
    // generic client declaration — browsers and curl default multipart parts
    // to application/octet-stream, which would otherwise stick to the row.
    let mime_type = request
        .mime_type
        .filter(|m| !m.is_empty() && m != "application/octet-stream")
        .or_else(|| {
            mime_guess::from_path(&actual_filename)
                .first()
                .map(|m| m.to_string())
        });

    // Universal extraction (agents/record/researcher.md D1): text-bearing uploads queue
    // for the document_extraction cron; everything else is 'skipped'.
    let extraction_status =
        if crate::extraction::doc_kind(mime_type.as_deref(), &actual_filename).is_some() {
            "pending"
        } else {
            "skipped"
        };

    // Insert database record
    let file_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &[&file_path_str]);
    sqlx::query(
        r#"
        INSERT INTO app_drive_files (id, path, filename, mime_type, size_bytes, parent_id, is_folder, sha256_hash, extraction_status)
        VALUES ($1, $2, $3, $4, $5, $6, FALSE, $7, $8)
        "#,
    )
    .bind(&file_id)
    .bind(&file_path_str)
    .bind(&actual_filename)
    .bind(&mime_type)
    .bind(size_bytes)
    .bind(&parent_id)
    .bind(&hash)
    .bind(extraction_status)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to insert file record: {e}")))?;

    // Update usage
    update_usage_add(pool, size_bytes, false).await?;

    // Return the created file
    get_file_metadata(pool, &file_id).await
}

/// Queue a file for (re-)extraction. Used by the UI's retry affordance on
/// `failed` chips and after installing a missing extractor (e.g. pdfium).
/// Only text-bearing files can queue; others stay `skipped`.
pub async fn reextract_file(pool: &PgPool, file_id: &str) -> Result<DriveFile> {
    let file = get_file_metadata(pool, file_id).await?;
    if file.is_folder {
        return Err(Error::InvalidInput("Cannot extract a folder".into()));
    }
    if crate::extraction::doc_kind(file.mime_type.as_deref(), &file.filename).is_none() {
        return Err(Error::InvalidInput(
            "This file type has no text to extract".into(),
        ));
    }
    sqlx::query(
        "UPDATE app_drive_files SET extraction_status = 'pending', updated_at = now() WHERE id = $1",
    )
    .bind(file_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to queue extraction: {e}")))?;
    get_file_metadata(pool, file_id).await
}

/// Upload a file to a system path (like `.media/`)
///
/// Similar to `upload_file` but allows hidden folder paths.
/// Used internally for media storage.
pub async fn upload_system_file(
    pool: &PgPool,
    config: &DriveConfig,
    path: &str,
    filename: &str,
    mime_type: Option<String>,
    data: &[u8],
) -> Result<DriveFile> {
    upload_system_file_as(pool, config, path, filename, mime_type, data, None).await
}

/// [`upload_system_file`], the row given `id` when there is one: a page's
/// file, whose block named its Drive id before the bytes arrived
/// (`api::media::store_page_file`). Without one the id is derived from the
/// path, as every other file's is. Nothing reads a file's id back from its
/// path (a moved file keeps its id), so a given id is one more id.
pub async fn upload_system_file_as(
    pool: &PgPool,
    config: &DriveConfig,
    path: &str,
    filename: &str,
    mime_type: Option<String>,
    data: &[u8],
    id: Option<&str>,
) -> Result<DriveFile> {
    store_system_file(pool, config, path, filename, mime_type, data, id).await?.ok_or_else(|| {
        Error::InvalidInput(
            "Your server is out of space, so it didn't save this file. Empty the trash in Drive or \
             delete something large, then upload again."
                .into(),
        )
    })
}

/// [`upload_system_file_as`], with no room said as `None` rather than as an
/// error, for a caller that answers it otherwise (a page's file stops short
/// of a refusal). A file already at the path is that file, room or not: it
/// takes no more of the disk, and it is what a retry after a lost answer
/// finds.
pub async fn store_system_file(
    pool: &PgPool,
    config: &DriveConfig,
    path: &str,
    filename: &str,
    mime_type: Option<String>,
    data: &[u8],
    id: Option<&str>,
) -> Result<Option<DriveFile>> {
    // Validate path (allows hidden folders)
    let validated_path = validate_system_path(path)?;

    let size_bytes = data.len() as i64;

    // Build storage key (relative path)
    let file_path = if validated_path.as_os_str().is_empty() {
        PathBuf::from(filename)
    } else {
        validated_path.join(filename)
    };
    let file_path_str = file_path.to_string_lossy().to_string();

    // Check if file already exists (for dedup - just return existing)
    let existing = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE path = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(&file_path_str)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to check existing file: {e}")))?;

    if let Some(existing_file) = existing {
        // File already exists (content-addressed dedup)
        return Ok(Some(existing_file));
    }

    if !check_quota(config, size_bytes).await? {
        return Ok(None);
    }

    // Calculate SHA-256 hash
    let mut hasher = Sha256::new();
    hasher.update(data);
    let hash = format!("{:x}", hasher.finalize());

    config
        .storage
        .upload(&file_path_str, data.to_vec())
        .await
        .map_err(|e| Error::Storage(format!("Failed to upload file: {e}")))?;

    // Get or create parent folder record (using system path)
    let parent_id = if validated_path.as_os_str().is_empty() {
        None
    } else {
        let parent_path = validated_path.to_string_lossy().to_string();
        get_or_create_system_folder_record(pool, &parent_path).await?
    };

    // Determine MIME type
    let mime_type = mime_type.or_else(|| {
        mime_guess::from_path(filename)
            .first()
            .map(|m| m.to_string())
    });

    // Insert database record
    let file_id = id
        .map(str::to_string)
        .unwrap_or_else(|| ids::generate_id(ids::DRIVE_FILE_PREFIX, &[&file_path_str]));
    sqlx::query(
        r#"
        INSERT INTO app_drive_files (id, path, filename, mime_type, size_bytes, parent_id, is_folder, sha256_hash)
        VALUES ($1, $2, $3, $4, $5, $6, FALSE, $7)
        "#,
    )
    .bind(&file_id)
    .bind(&file_path_str)
    .bind(filename)
    .bind(&mime_type)
    .bind(size_bytes)
    .bind(&parent_id)
    .bind(&hash)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to insert file record: {e}")))?;

    // Update usage
    update_usage_add(pool, size_bytes, false).await?;

    // Return the created file
    get_file_metadata(pool, &file_id).await.map(Some)
}

/// Get or create a system folder record (allows hidden folders like `.media`)
async fn get_or_create_system_folder_record(
    pool: &PgPool,
    path: &str,
) -> Result<Option<String>> {
    if path.is_empty() {
        return Ok(None);
    }

    // Check if folder exists
    let existing = sqlx::query_scalar::<_, String>(
        "SELECT id FROM app_drive_files WHERE path = $1 AND is_folder = TRUE",
    )
    .bind(path)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to check folder: {e}")))?;

    if let Some(id) = existing {
        // A write into a trashed folder brings the folder back. Otherwise the
        // new file is live but hidden under a trashed parent, and the trash
        // purge would delete it with the folder.
        restore_ancestors(pool, &id).await?;
        return Ok(Some(id));
    }

    // Create folder record (and parents recursively)
    let path_buf = PathBuf::from(path);
    let parent_path = path_buf.parent().map(|p| p.to_string_lossy().to_string());
    let filename = path_buf
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    let parent_id = if let Some(pp) = parent_path {
        if pp.is_empty() {
            None
        } else {
            Box::pin(get_or_create_system_folder_record(pool, &pp)).await?
        }
    } else {
        None
    };

    let folder_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &[path]);
    sqlx::query(
        r#"
        INSERT INTO app_drive_files (id, path, filename, size_bytes, parent_id, is_folder)
        VALUES ($1, $2, $3, 0, $4, TRUE)
        ON CONFLICT (path) DO NOTHING
        "#,
    )
    .bind(&folder_id)
    .bind(path)
    .bind(&filename)
    .bind(&parent_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to create folder record: {e}")))?;

    // Return the ID (may be different if another process created it)
    let id = sqlx::query_scalar::<_, String>(
        "SELECT id FROM app_drive_files WHERE path = $1 AND is_folder = TRUE",
    )
    .bind(path)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get folder: {e}")))?;

    Ok(id)
}

/// Find a file by path (including system paths)
pub async fn get_file_by_path(pool: &PgPool, path: &str) -> Result<DriveFile> {
    let file = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE path = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(path)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get file: {e}")))?
    .ok_or_else(|| Error::NotFound(format!("File not found: {path}")))?;

    Ok(file)
}

/// Download a file (loads into memory - use download_file_stream for large files)
///
/// For lake objects (virtual:lake:object:*), use `download_lake_object` instead.
pub async fn download_file(
    pool: &PgPool,
    config: &DriveConfig,
    file_id: &str,
) -> Result<(DriveFile, Vec<u8>)> {
    // Check if this is a lake object - these need special handling via storage layer
    if is_lake_object_id(file_id) {
        return Err(Error::InvalidInput(
            "Download lake objects through the storage API".into(),
        ));
    }

    // Check for lake folders
    if is_lake_folder_id(file_id) {
        return Err(Error::InvalidInput("Cannot download a folder".into()));
    }

    let file = get_file_metadata(pool, file_id).await?;

    if file.is_folder {
        return Err(Error::InvalidInput("Cannot download a folder".into()));
    }

    // Check if file is deleted
    if file.deleted_at.is_some() {
        return Err(Error::NotFound("File is in trash".into()));
    }

    let data = config
        .storage
        .download(&file.path)
        .await
        .map_err(|e| Error::Storage(format!("Failed to download file: {e}")))?;

    Ok((file, data))
}

/// Download a lake object (ELT stream archive)
///
/// Lake objects are stored in the data lake with optional encryption.
/// This function retrieves the object using the storage abstraction.
///
/// # Arguments
/// * `pool` - Database connection pool
/// * `storage` - Storage backend
/// * `file_id` - Virtual lake object ID (e.g., "virtual:lake:object:abc123")
///
/// # Returns
/// Tuple of (DriveFile metadata, raw bytes)
pub async fn download_lake_object(
    _pool: &PgPool,
    _storage: &crate::storage::Storage,
    file_id: &str,
) -> Result<(DriveFile, Vec<u8>)> {
    // Post actions-cutover: lake objects no longer exist; return NotFound.
    Err(Error::NotFound(format!(
        "Lake object not found: {file_id}"
    )))
}

/// Download a file as a stream (for HTTP streaming responses)
///
/// Returns the file metadata, the total on-disk size, and a byte stream —
/// ranged when `range = Some((start, len))` (pre-validated by the caller),
/// full otherwise. The file is streamed from disk, never buffered whole.
///
/// For lake objects, use `download_lake_object` instead (streaming not yet supported).
pub async fn download_file_stream(
    pool: &PgPool,
    config: &DriveConfig,
    file_id: &str,
    range: Option<(u64, u64)>,
) -> Result<(
    DriveFile,
    u64,
    futures::stream::BoxStream<'static, std::io::Result<Bytes>>,
)> {
    // Check if this is a lake object
    if is_lake_object_id(file_id) {
        return Err(Error::InvalidInput(
            "Download lake objects through the storage API".into(),
        ));
    }

    // Check for lake folders
    if is_lake_folder_id(file_id) {
        return Err(Error::InvalidInput("Cannot download a folder".into()));
    }

    let file = get_file_metadata(pool, file_id).await?;

    if file.is_folder {
        return Err(Error::InvalidInput("Cannot download a folder".into()));
    }

    // Check if file is deleted
    if file.deleted_at.is_some() {
        return Err(Error::NotFound("File is in trash".into()));
    }

    let (total, stream) = config
        .storage
        .read_stream(&file.path, range)
        .await
        .map_err(|e| Error::Storage(format!("Failed to open file stream: {e}")))?;

    Ok((file, total, stream))
}

/// Soft delete a file or folder (moves to trash)
///
/// Files remain on disk but are marked as deleted. They will be permanently
/// removed after 30 days by the trash purge job.
///
/// System folders (`.media`, `.lake`) are protected and cannot be deleted.
pub async fn delete_file(pool: &PgPool, _config: &DriveConfig, file_id: &str) -> Result<()> {
    let file = get_file_metadata(pool, file_id).await?;

    // Protect system folders from deletion
    if is_protected_path(&file.path) {
        return Err(Error::InvalidInput(
            "Cannot delete system folder or its contents".into(),
        ));
    }

    // Check if already deleted
    if file.deleted_at.is_some() {
        return Err(Error::InvalidInput("File is already in trash".into()));
    }

    // No usage tally here: the old trash_bytes/trash_count columns were
    // written on every path and read by nothing (dropped 2026-08-28) —
    // anything that wants trash totals computes from app_drive_files.

    // A file is a subtree of one, so a folder and a file take the same path.
    soft_delete_subtree(pool, &file.id).await?;

    Ok(())
}

/// Soft-delete a row and everything under it, in one statement.
///
/// The single statement is the point, not an optimization: `now()` is the
/// transaction timestamp, so every row this takes gets the *same* `deleted_at`,
/// and that shared stamp is the only record of which rows one delete took.
/// `restore_file` reads it to put back exactly this delete — a row-at-a-time
/// recursion stamps each row with its own transaction's clock, and a restore
/// then cannot tell this delete's rows from a file the user trashed on its own.
///
/// Rows already in the trash are left alone, and the walk stops at them: a
/// folder trashed earlier keeps its own stamp, so restoring it later still
/// restores its own contents.
async fn soft_delete_subtree(pool: &PgPool, root_id: &str) -> Result<()> {
    sqlx::query(
        r#"
        WITH RECURSIVE subtree AS (
            SELECT id FROM app_drive_files
            WHERE id = $1 AND deleted_at IS NULL
            UNION ALL
            SELECT child.id
            FROM app_drive_files child
            JOIN subtree ON child.parent_id = subtree.id
            WHERE child.deleted_at IS NULL
        )
        UPDATE app_drive_files
        SET deleted_at = now()
        WHERE id IN (SELECT id FROM subtree)
        "#,
    )
    .bind(root_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to soft delete: {e}")))?;

    Ok(())
}

/// Before a trashed folder is purged: restore the folders above any live row
/// inside it, and say whether there was one.
///
/// A live row can sit under a trashed folder when it was written there by a
/// path that skipped the folder lookup, or before that lookup restored the
/// folder. `parent_id` cascades on delete, so purging the folder would take
/// that row with it. Restoring the chain above it shows the file again, and
/// the trashed rows beside it are purged on their own later.
async fn bring_back_live_contents(pool: &PgPool, folder_id: &str) -> Result<bool> {
    let live_parents = sqlx::query_scalar::<_, String>(
        r#"
        WITH RECURSIVE subtree AS (
            SELECT id, parent_id, deleted_at FROM app_drive_files WHERE parent_id = $1
            UNION ALL
            SELECT child.id, child.parent_id, child.deleted_at
            FROM app_drive_files child
            JOIN subtree ON child.parent_id = subtree.id
        )
        SELECT DISTINCT parent_id FROM subtree
        WHERE deleted_at IS NULL AND parent_id IS NOT NULL
        "#,
    )
    .bind(folder_id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to check folder contents: {e}")))?;

    for parent_id in &live_parents {
        restore_ancestors(pool, parent_id).await?;
    }
    Ok(!live_parents.is_empty())
}

/// Recursively permanently delete a trashed folder and its contents from
/// storage and DB. Every delete here matches trashed rows only, so a row that
/// was restored while the purge ran stays, and so does everything under it.
async fn hard_delete_folder_recursive(
    pool: &PgPool,
    config: &DriveConfig,
    folder: &DriveFile,
) -> Result<()> {
    let children = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE parent_id = $1 AND deleted_at IS NOT NULL
        "#,
    )
    .bind(&folder.id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list folder contents: {e}")))?;

    // Recursively delete children
    for child in children {
        if child.is_folder {
            Box::pin(hard_delete_folder_recursive(pool, config, &child)).await?;
        } else {
            remove_blob(config, &child.path).await?;

            sqlx::query("DELETE FROM app_drive_files WHERE id = $1 AND deleted_at IS NOT NULL")
                .bind(&child.id)
                .execute(pool)
                .await
                .map_err(|e| Error::Database(format!("Failed to delete file record: {e}")))?;
            update_usage_remove(pool, child.size_bytes, false).await?;
        }
    }

    // Folders only exist as DB rows, so there is nothing to remove from storage.
    sqlx::query("DELETE FROM app_drive_files WHERE id = $1 AND deleted_at IS NOT NULL")
        .bind(&folder.id)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to delete folder record: {e}")))?;

    update_usage_remove(pool, 0, true).await?;

    Ok(())
}

// =============================================================================
// Trash Operations
// =============================================================================

/// List files in trash (deleted within last 30 days)
/// List the app's internal media — the `.media/` system folder.
///
/// These are assets the app itself made or uses (pasted pictures, generated
/// images), not files the user filed in Drive. `list_files` hides them on purpose
/// (`filename NOT LIKE '.%'`), which is right for the Drive browser and wrong for
/// the App Media tab, whose entire job is to show them.
///
/// Read-only by design: nothing here is user-authored, and deleting an asset the
/// app is still referencing breaks the thing that references it.
pub async fn list_media(pool: &PgPool) -> Result<Vec<DriveFile>> {
    let files = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE deleted_at IS NULL
          AND is_folder = false
          AND path LIKE '.media/%'
        ORDER BY created_at DESC
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list media: {e}")))?;

    Ok(files)
}

pub async fn list_trash(pool: &PgPool) -> Result<Vec<DriveFile>> {
    let files = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE deleted_at IS NOT NULL
          AND deleted_at > now() - interval '30 days'
        ORDER BY deleted_at DESC
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list trash: {e}")))?;

    Ok(files)
}

/// Restore a file or folder from trash.
///
/// Restores exactly what one delete took, and nothing else. `delete_file`
/// stamps every row in a subtree with one `deleted_at`, so that timestamp is
/// the batch marker: restoring a folder clears the trash flag on the
/// descendants carrying the same stamp and leaves anything trashed separately
/// — a file the user deleted on its own beforehand — where it is.
///
/// Ancestors come back as empty shells. Restoring one file out of a trashed
/// folder needs somewhere to put it, not its siblings back.
///
/// Folders trashed by the row-at-a-time delete this replaced carry a different
/// stamp on every row, so those still restore as a shell — their contents are
/// listed in Recently deleted individually and restore from there.
pub async fn restore_file(pool: &PgPool, file_id: &str) -> Result<DriveFile> {
    let file = get_file_metadata(pool, file_id).await?;

    let Some(batch) = file.deleted_at else {
        return Err(Error::InvalidInput("File is not in trash".into()));
    };

    // Up first: a restored row needs a live parent to appear under.
    if let Some(ref parent_id) = file.parent_id {
        restore_ancestors(pool, parent_id).await?;
    }

    let restored_path = restore_row(pool, &file.id, &file.path, &file.filename).await?;

    // Then down, for a folder: the rows this same delete trashed.
    if file.is_folder {
        restore_subtree(pool, &file.id, &restored_path, batch).await?;
    }

    get_file_metadata(pool, file_id).await
}

/// Walk up from a parent, restoring each trashed ancestor — the row only.
///
/// Deliberately not `restore_file`: that would restore the ancestor's whole
/// subtree, so pulling one file out of the trash would drag back every sibling
/// the same delete took.
async fn restore_ancestors(pool: &PgPool, parent_id: &str) -> Result<()> {
    // absent-ok: a missing parent row means the file restores at its path with
    // no folder row above it, which is what the listing already tolerates.
    let Ok(parent) = get_file_metadata(pool, parent_id).await else {
        return Ok(());
    };

    if parent.deleted_at.is_none() {
        return Ok(());
    }

    if let Some(ref grandparent_id) = parent.parent_id {
        Box::pin(restore_ancestors(pool, grandparent_id)).await?;
    }

    restore_row(pool, &parent.id, &parent.path, &parent.filename).await?;

    Ok(())
}

/// Clear `deleted_at` on one row at `target_path`, renaming past any live
/// occupant of that path. Returns the path the row ended up with.
///
/// The rename is defensive. Every writer that could take a trashed row's path
/// — `upload_file`, `create_folder`, `move_file`, `get_unique_path` — counts
/// trashed rows when it checks, precisely so a live row cannot sit on one. It
/// stays because the id is derived from the path and a collision here would be
/// silent, and because the returned path is what the subtree below is rebuilt
/// from.
async fn restore_row(
    pool: &PgPool,
    id: &str,
    target_path: &str,
    filename: &str,
) -> Result<String> {
    let conflict = sqlx::query_scalar::<_, String>(
        r#"
        SELECT id FROM app_drive_files
        WHERE path = $1 AND deleted_at IS NULL AND id != $2
        "#,
    )
    .bind(target_path)
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to check conflict: {e}")))?;

    let (path, filename) = if conflict.is_some() {
        let unique = get_unique_path(pool, target_path).await?;
        let renamed = PathBuf::from(&unique)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| filename.to_string());
        (unique, renamed)
    } else {
        (target_path.to_string(), filename.to_string())
    };

    sqlx::query(
        r#"
        UPDATE app_drive_files
        SET deleted_at = NULL, path = $1, filename = $2, updated_at = now()
        WHERE id = $3
        "#,
    )
    .bind(&path)
    .bind(&filename)
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to restore file: {e}")))?;

    Ok(path)
}

/// Restore the descendants that `batch` took, under an already-restored folder.
///
/// Top-down, one row at a time, because each child's path is rebuilt from its
/// restored parent's: if a folder was renamed past a conflict on the way back,
/// everything beneath it has to move with it, and each row gets its own
/// conflict check as it lands.
///
/// `deleted_at = batch` is an exact match on purpose. Folders trashed before
/// this delete carry an earlier stamp and stay in the trash with their own
/// contents intact, restorable on their own.
async fn restore_subtree(
    pool: &PgPool,
    folder_id: &str,
    folder_path: &str,
    batch: Timestamp,
) -> Result<()> {
    let children = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE parent_id = $1 AND deleted_at = $2
        "#,
    )
    .bind(folder_id)
    .bind(batch)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list trashed folder contents: {e}")))?;

    for child in children {
        let target_path = format!("{}/{}", folder_path, child.filename);
        let restored_path = restore_row(pool, &child.id, &target_path, &child.filename).await?;

        if child.is_folder {
            Box::pin(restore_subtree(pool, &child.id, &restored_path, batch)).await?;
        }
    }

    Ok(())
}

/// Permanently delete a single file (bypasses trash or from trash)
pub async fn purge_file(pool: &PgPool, config: &DriveConfig, file_id: &str) -> Result<()> {
    let file = get_file_metadata(pool, file_id).await?;

    if file.is_folder {
        if bring_back_live_contents(pool, &file.id).await? {
            return Err(Error::InvalidInput(
                "This folder holds a file saved after the folder was deleted. The folder is back in your files. Delete what you don't need from there."
                    .into(),
            ));
        }
        hard_delete_folder_recursive(pool, config, &file).await?;
    } else {
        remove_blob(config, &file.path).await?;

        // Delete from database
        sqlx::query("DELETE FROM app_drive_files WHERE id = $1")
            .bind(file_id)
            .execute(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to delete file record: {e}")))?;

        // Update usage
        update_usage_remove(pool, file.size_bytes, false).await?;
    }

    Ok(())
}

/// Empty all files from trash (permanent delete)
pub async fn empty_trash(pool: &PgPool, config: &DriveConfig) -> Result<u64> {
    let trash_files = list_trash(pool).await?;
    let mut deleted_count = 0u64;

    for file in &trash_files {
        // Only delete top-level items (children will be deleted recursively)
        if file.parent_id.is_none()
            || !trash_files
                .iter()
                .any(|f| Some(&f.id) == file.parent_id.as_ref())
        {
            if let Err(e) = purge_file(pool, config, &file.id).await {
                tracing::warn!("Failed to purge file {} from trash: {}", file.id, e);
            } else {
                deleted_count += 1;
            }
        }
    }

    Ok(deleted_count)
}

/// Purge files that have been in the trash for more than 30 days: the end of
/// the wait Recently deleted promises. [`list_trash`] stops showing a file at
/// 30 days, so without this a file past it is in nobody's view and still on
/// disk. The sweeper calls it (`maintenance::sweeper`).
///
/// Only the top of each trashed tree is purged, as [`empty_trash`] does: a
/// folder's purge takes its contents with it, and purging a child the folder
/// already took would fail.
pub async fn purge_old_trash(pool: &PgPool, config: &DriveConfig) -> Result<u64> {
    let old_files = sqlx::query_as::<_, DriveFile>(
        r#"
        SELECT id, path, filename, mime_type, size_bytes,
               is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
        FROM app_drive_files
        WHERE deleted_at IS NOT NULL
          AND deleted_at < now() - interval '30 days'
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list old trash: {e}")))?;

    let mut purged_count = 0u64;

    for file in &old_files {
        let parent_also_expired = file
            .parent_id
            .as_ref()
            .is_some_and(|p| old_files.iter().any(|f| &f.id == p));
        if parent_also_expired {
            continue;
        }
        match purge_file(pool, config, &file.id).await {
            Ok(_) => {
                purged_count += 1;
                tracing::debug!("Purged old trash file: {}", file.path);
            }
            Err(e) => {
                tracing::warn!("Failed to purge old trash file {}: {}", file.path, e);
            }
        }
    }

    if purged_count > 0 {
        tracing::info!(
            "Purged {} files from trash (older than 30 days)",
            purged_count
        );
    }

    Ok(purged_count)
}

/// Get a unique path by appending (1), (2), etc.
async fn get_unique_path(pool: &PgPool, original_path: &str) -> Result<String> {
    let path_buf = PathBuf::from(original_path);
    let stem = path_buf
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let extension = path_buf
        .extension()
        .map(|s| s.to_string_lossy().to_string());
    let parent = path_buf
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    for i in 1..1000 {
        let new_filename = match &extension {
            Some(ext) => format!("{} ({}).{}", stem, i, ext),
            None => format!("{} ({})", stem, i),
        };
        let new_path = if parent.is_empty() {
            new_filename
        } else {
            format!("{}/{}", parent, new_filename)
        };

        // Consider trashed rows too: their path-derived id still occupies the
        // primary key, so a "free" path must be free of ALL rows or the caller
        // will collide on insert.
        let exists = sqlx::query_scalar::<_, String>(
            "SELECT id FROM app_drive_files WHERE path = $1",
        )
        .bind(&new_path)
        .fetch_optional(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to check path: {e}")))?;

        if exists.is_none() {
            return Ok(new_path);
        }
    }

    Err(Error::InvalidInput(
        "Could not find unique filename after 1000 attempts".into(),
    ))
}

/// Create a folder.
///
/// Folders exist only as DB rows; files are stored on disk under their full
/// path (e.g. `documents/2024/report.pdf`). Parent directories on disk are
/// created lazily when files are written.
pub async fn create_folder(
    pool: &PgPool,
    _config: &DriveConfig,
    request: CreateFolderRequest,
) -> Result<DriveFile> {
    // Validate path and name
    let validated_path = validate_drive_path(&request.path)?;
    validate_filename(&request.name)?;

    // Build full path
    let folder_path = if validated_path.as_os_str().is_empty() {
        PathBuf::from(&request.name)
    } else {
        validated_path.join(&request.name)
    };
    let folder_path_str = folder_path.to_string_lossy().to_string();

    // Check if already exists
    let existing = sqlx::query_scalar::<_, String>("SELECT id FROM app_drive_files WHERE path = $1")
        .bind(&folder_path_str)
        .fetch_optional(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to check existing folder: {e}")))?;

    if existing.is_some() {
        return Err(Error::InvalidInput(format!(
            "Folder already exists: {}",
            folder_path_str
        )));
    }

    // Get or create parent folder record
    let parent_id = if validated_path.as_os_str().is_empty() {
        None
    } else {
        let parent_path = validated_path.to_string_lossy().to_string();
        get_or_create_folder_record(pool, &parent_path).await?
    };

    // Insert database record
    let folder_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &[&folder_path_str]);
    sqlx::query(
        r#"
        INSERT INTO app_drive_files (id, path, filename, size_bytes, parent_id, is_folder)
        VALUES ($1, $2, $3, 0, $4, TRUE)
        "#,
    )
    .bind(&folder_id)
    .bind(&folder_path_str)
    .bind(&request.name)
    .bind(&parent_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to insert folder record: {e}")))?;

    // Update usage
    update_usage_add(pool, 0, true).await?;

    get_file_metadata(pool, &folder_id).await
}

/// Move or rename a file/folder.
///
/// System folders (`.media`, `.lake`) are protected and cannot be moved.
/// Files are moved via copy-then-delete since the storage trait has no rename.
/// Folder moves cascade to every descendant file.
pub async fn move_file(
    pool: &PgPool,
    config: &DriveConfig,
    file_id: &str,
    new_path: &str,
) -> Result<DriveFile> {
    let file = get_file_metadata(pool, file_id).await?;

    // Protect system folders from being moved
    if is_protected_path(&file.path) {
        return Err(Error::InvalidInput(
            "Cannot move system folder or its contents".into(),
        ));
    }

    // Prevent moving into system folders
    if is_protected_path(new_path) {
        return Err(Error::InvalidInput(
            "Cannot move files into system folders".into(),
        ));
    }

    // Validate new path
    let validated_new_path = validate_drive_path(new_path)?;
    let new_path_str = validated_new_path.to_string_lossy().to_string();

    // Check if destination exists
    let existing = sqlx::query_scalar::<_, String>("SELECT id FROM app_drive_files WHERE path = $1")
        .bind(&new_path_str)
        .fetch_optional(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to check destination: {e}")))?;

    if existing.is_some() {
        return Err(Error::InvalidInput(format!(
            "Destination already exists: {}",
            new_path_str
        )));
    }

    // Storage trait has no rename — copy then delete.
    if !file.is_folder {
        // Download from old path
        let data = config
            .storage
            .download(&file.path)
            .await
            .map_err(|e| Error::Storage(format!("Failed to read file for move: {e}")))?;

        // Upload to new path
        config
            .storage
            .upload(&new_path_str, data)
            .await
            .map_err(|e| Error::Storage(format!("Failed to write file to new location: {e}")))?;

        // The old blob is deleted below, only after the row names the new
        // path — aborting between delete and UPDATE would leave the row
        // pointing at a blob that no longer exists.
    }

    // Extract new filename
    let new_filename = validated_new_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| file.filename.clone());

    // Get new parent
    let new_parent_id = if let Some(parent) = validated_new_path.parent() {
        let parent_str = parent.to_string_lossy().to_string();
        if parent_str.is_empty() {
            None
        } else {
            get_or_create_folder_record(pool, &parent_str).await?
        }
    } else {
        None
    };

    // Update database record for the file/folder itself
    sqlx::query(
        r#"
        UPDATE app_drive_files
        SET path = $1, filename = $2, parent_id = $3, updated_at = now()
        WHERE id = $4
        "#,
    )
    .bind(&new_path_str)
    .bind(&new_filename)
    .bind(&new_parent_id)
    .bind(file_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to update file record: {e}")))?;

    if !file.is_folder {
        // Row now names the new path; the copy at the old path can go. A
        // failure here leaks the old blob but says so; retrying the move is
        // not possible (the row moved), so surfacing is all we can do.
        remove_blob(config, &file.path).await?;
    }

    // For folders: update all descendant paths and move files in storage
    if file.is_folder {
        let old_prefix = &file.path;

        // Get all descendant files (not folders) to move in storage
        let descendants = sqlx::query_as::<_, DriveFile>(
            r#"
            SELECT id, path, filename, mime_type, size_bytes,
                   is_folder, parent_id, sha256_hash, extraction_status, deleted_at, created_at, updated_at
            FROM app_drive_files
            WHERE path LIKE $1 AND is_folder = FALSE AND deleted_at IS NULL
            "#,
        )
        .bind(format!("{}/%", old_prefix))
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to list folder contents: {e}")))?;

        // Copy each descendant blob to its new path; originals are deleted
        // only after the path UPDATE below lands. Aborting anywhere before
        // then leaves every blob at its old path — where the DB still points
        // — and stray new-path copies are overwritten on a retry.
        let mut old_blobs = Vec::with_capacity(descendants.len());
        for descendant in &descendants {
            let old_file_path = &descendant.path;
            let new_file_path = old_file_path.replacen(old_prefix, &new_path_str, 1);

            let data = match config.storage.download(old_file_path).await {
                Ok(data) => data,
                // absent-ok: a row can outlive its blob; nothing to copy,
                // and the path UPDATE below renames the row either way.
                Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => {
                    return Err(Error::Storage(format!(
                        "Failed to read {old_file_path} for move: {e}"
                    )))
                }
            };
            config.storage.upload(&new_file_path, data).await.map_err(|e| {
                Error::Storage(format!("Failed to write {new_file_path} for move: {e}"))
            })?;
            old_blobs.push(old_file_path.clone());
        }

        // Update all descendant paths in database
        let old_prefix_len = file.path.chars().count() as i64 + 1; // +1 because SQL substr is 1-based
        let like_pattern = format!("{}/%", file.path);
        sqlx::query(
            r#"
            UPDATE app_drive_files
            SET path = $1 || substr(path, $2),
                updated_at = now()
            WHERE path LIKE $3
            "#,
        )
        .bind(&new_path_str)
        .bind(old_prefix_len)
        .bind(&like_pattern)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to update descendant paths: {e}")))?;

        // Rows now name the new paths; the copies at the old paths can go.
        for old_blob in &old_blobs {
            remove_blob(config, old_blob).await?;
        }
    }

    get_file_metadata(pool, file_id).await
}

// =============================================================================
// Helper Functions
// =============================================================================

/// Get or create a folder record in the database
async fn get_or_create_folder_record(pool: &PgPool, path: &str) -> Result<Option<String>> {
    if path.is_empty() {
        return Ok(None);
    }

    // Check if folder exists
    let existing = sqlx::query_scalar::<_, String>(
        "SELECT id FROM app_drive_files WHERE path = $1 AND is_folder = TRUE",
    )
    .bind(path)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to check folder: {e}")))?;

    if let Some(id) = existing {
        // A write into a trashed folder brings the folder back. Otherwise the
        // new file is live but hidden under a trashed parent, and the trash
        // purge would delete it with the folder.
        restore_ancestors(pool, &id).await?;
        return Ok(Some(id));
    }

    // Create folder record (and parents recursively)
    let path_buf = PathBuf::from(path);
    let parent_path = path_buf.parent().map(|p| p.to_string_lossy().to_string());
    let filename = path_buf
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    let parent_id = if let Some(pp) = parent_path {
        if pp.is_empty() {
            None
        } else {
            Box::pin(get_or_create_folder_record(pool, &pp)).await?
        }
    } else {
        None
    };

    let folder_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &[path]);
    sqlx::query(
        r#"
        INSERT INTO app_drive_files (id, path, filename, size_bytes, parent_id, is_folder)
        VALUES ($1, $2, $3, 0, $4, TRUE)
        ON CONFLICT (path) DO NOTHING
        "#,
    )
    .bind(&folder_id)
    .bind(path)
    .bind(&filename)
    .bind(&parent_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to create folder record: {e}")))?;

    // Return the ID (may be different if another process created it)
    let id = sqlx::query_scalar::<_, String>(
        "SELECT id FROM app_drive_files WHERE path = $1 AND is_folder = TRUE",
    )
    .bind(path)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get folder: {e}")))?;

    Ok(id)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_drive_path_valid() {
        assert!(validate_drive_path("").is_ok());
        assert!(validate_drive_path("test.txt").is_ok());
        assert!(validate_drive_path("folder/file.pdf").is_ok());
        assert!(validate_drive_path("deep/nested/path/file.txt").is_ok());
    }

    #[test]
    fn test_validate_drive_path_traversal() {
        assert!(validate_drive_path("../etc/passwd").is_err());
        assert!(validate_drive_path("folder/../../../etc/passwd").is_err());
        assert!(validate_drive_path("folder/..").is_err());
    }

    #[test]
    fn test_validate_drive_path_absolute() {
        assert!(validate_drive_path("/etc/passwd").is_err());
        assert!(validate_drive_path("/home/user/file.txt").is_err());
    }

    #[test]
    fn test_validate_drive_path_hidden() {
        assert!(validate_drive_path(".hidden").is_err());
        assert!(validate_drive_path("folder/.git/config").is_err());
    }

    #[test]
    fn test_validate_filename() {
        assert!(validate_filename("test.txt").is_ok());
        assert!(validate_filename("my file.pdf").is_ok());
        assert!(validate_filename("path/to/file.txt").is_err());
        assert!(validate_filename("").is_err());
        assert!(validate_filename(".hidden").is_err());
    }

    #[test]
    fn test_is_system_path() {
        // System paths (start with .)
        assert!(is_system_path(".media"));
        assert!(is_system_path(".media/ab/file.png"));
        assert!(is_system_path(".lake"));
        assert!(is_system_path(".lake/provider/stream"));

        // Non-system paths
        assert!(!is_system_path("documents"));
        assert!(!is_system_path("photos/vacation"));
        assert!(!is_system_path("my.file.txt")); // dot in filename is fine
    }

    #[test]
    fn test_is_protected_path() {
        // Protected paths
        assert!(is_protected_path(".media"));
        assert!(is_protected_path(".media/ab/file.png"));
        assert!(is_protected_path(".lake"));
        assert!(is_protected_path(".lake/provider/stream"));

        // Non-protected paths
        assert!(!is_protected_path("documents"));
        assert!(!is_protected_path("photos/vacation"));
        assert!(!is_protected_path(".other")); // other hidden folders are not protected
    }

    // =========================================================================
    // Trash: delete and restore have to take and give back the same rows
    // =========================================================================

    /// Insert a row directly. `upload_file` wants a storage backend and a soft
    /// delete never touches one, so the table is the whole fixture. Ids and
    /// parent links are built the way the writers build them — from the path.
    async fn seed(pool: &PgPool, path: &str, is_folder: bool) -> String {
        let id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &[path]);
        let buf = PathBuf::from(path);
        let filename = buf
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let parent_id = buf
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .filter(|p| !p.is_empty())
            .map(|p| ids::generate_id(ids::DRIVE_FILE_PREFIX, &[&p]));

        sqlx::query(
            "INSERT INTO app_drive_files (id, path, filename, size_bytes, parent_id, is_folder)
             VALUES ($1, $2, $3, 0, $4, $5)",
        )
        .bind(&id)
        .bind(path)
        .bind(&filename)
        .bind(&parent_id)
        .bind(is_folder)
        .execute(pool)
        .await
        .expect("seed row");

        id
    }

    async fn is_trashed(pool: &PgPool, path: &str) -> bool {
        sqlx::query_scalar::<_, Option<Timestamp>>(
            "SELECT deleted_at FROM app_drive_files WHERE path = $1",
        )
        .bind(path)
        .fetch_one(pool)
        .await
        .expect("row still exists")
        .is_some()
    }

    /// Past the 30-day wait, the sweeper's purge takes a trashed folder and
    /// its contents in one go and leaves a file trashed yesterday alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_trash_purge_takes_only_what_waited_30_days(pool: PgPool) {
        seed(&pool, "old", true).await;
        seed(&pool, "old/a.txt", false).await;
        seed(&pool, "old/sub", true).await;
        seed(&pool, "old/sub/b.txt", false).await;
        seed(&pool, "recent.txt", false).await;
        seed(&pool, "kept.txt", false).await;
        sqlx::query(
            "UPDATE app_drive_files SET deleted_at = now() - interval '31 days' WHERE path LIKE 'old%'",
        )
        .execute(&pool)
        .await
        .expect("trash the old tree");
        sqlx::query("UPDATE app_drive_files SET deleted_at = now() - interval '1 day' WHERE path = 'recent.txt'")
            .execute(&pool)
            .await
            .expect("trash the recent file");

        let dir = tempfile::tempdir().unwrap();
        let storage = crate::storage::Storage::file(dir.path().to_string_lossy().into_owned()).unwrap();
        let config = DriveConfig::new(Arc::new(storage));
        let purged = purge_old_trash(&pool, &config).await.expect("purge");

        assert_eq!(purged, 1, "the folder at the top of the old tree, once");
        let left: Vec<String> = sqlx::query_scalar("SELECT path FROM app_drive_files ORDER BY path")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(left, ["kept.txt", "recent.txt"]);
        assert!(is_trashed(&pool, "recent.txt").await, "a day in the trash is not 30");
    }

    /// A file saved under a trashed folder is live. The purge brings it and
    /// the folders above it back, and purges only what was trashed.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_trash_purge_keeps_a_live_file_under_a_trashed_folder(pool: PgPool) {
        seed(&pool, "old", true).await;
        seed(&pool, "old/a.txt", false).await;
        seed(&pool, "old/sub", true).await;
        seed(&pool, "old/sub/new.txt", false).await;
        sqlx::query(
            "UPDATE app_drive_files SET deleted_at = now() - interval '31 days' \
             WHERE path IN ('old', 'old/a.txt', 'old/sub')",
        )
        .execute(&pool)
        .await
        .expect("trash the tree, leaving the file saved later live");

        let dir = tempfile::tempdir().unwrap();
        let storage = crate::storage::Storage::file(dir.path().to_string_lossy().into_owned()).unwrap();
        let config = DriveConfig::new(Arc::new(storage));

        assert_eq!(purge_old_trash(&pool, &config).await.expect("first purge"), 0);
        assert!(!is_trashed(&pool, "old").await, "the folder above the live file is back");
        assert!(!is_trashed(&pool, "old/sub").await);
        assert!(!is_trashed(&pool, "old/sub/new.txt").await);

        assert_eq!(purge_old_trash(&pool, &config).await.expect("second purge"), 1);
        let left: Vec<String> = sqlx::query_scalar("SELECT path FROM app_drive_files ORDER BY path")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(left, ["old", "old/sub", "old/sub/new.txt"]);
    }

    /// Writing into a trashed folder brings the folder back, so the new file
    /// is not hidden under it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_write_into_a_trashed_folder_restores_it(pool: PgPool) {
        seed(&pool, "projects", true).await;
        sqlx::query("UPDATE app_drive_files SET deleted_at = now() WHERE path = 'projects'")
            .execute(&pool)
            .await
            .expect("trash the folder");

        get_or_create_folder_record(&pool, "projects").await.expect("lookup");

        assert!(!is_trashed(&pool, "projects").await);
    }

    /// Restore gives back everything that delete took, down the tree — and
    /// leaves alone a file the user had trashed on its own beforehand.
    ///
    /// Before this was symmetric, restoring a folder handed back an empty
    /// shell: the delete walked down, the restore only walked up, and the
    /// contents stayed in the trash with a live parent above them.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn restoring_a_folder_brings_back_what_that_delete_took(pool: PgPool) {
        seed(&pool, "docs", true).await;
        seed(&pool, "docs/notes.txt", false).await;
        seed(&pool, "docs/sub", true).await;
        seed(&pool, "docs/sub/deep.txt", false).await;
        seed(&pool, "docs/old.txt", false).await;

        // Trashed on its own an hour ago. Stamped explicitly rather than by a
        // second delete call so the test turns on the stamp, not on whether
        // two transactions happened to land on different microseconds.
        sqlx::query("UPDATE app_drive_files SET deleted_at = now() - interval '1 hour' WHERE path = $1")
            .bind("docs/old.txt")
            .execute(&pool)
            .await
            .expect("trash the odd one out");

        let folder_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &["docs"]);
        soft_delete_subtree(&pool, &folder_id).await.expect("delete");

        assert!(is_trashed(&pool, "docs/sub/deep.txt").await, "delete walks down");

        restore_file(&pool, &folder_id).await.expect("restore");

        assert!(!is_trashed(&pool, "docs").await);
        assert!(!is_trashed(&pool, "docs/notes.txt").await);
        assert!(!is_trashed(&pool, "docs/sub").await);
        assert!(!is_trashed(&pool, "docs/sub/deep.txt").await);
        assert!(
            is_trashed(&pool, "docs/old.txt").await,
            "a file trashed before this delete is not part of it"
        );
    }

    /// Restoring one file out of a trashed folder gives it a place to live,
    /// not its siblings back.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn restoring_one_file_leaves_its_siblings_in_the_trash(pool: PgPool) {
        seed(&pool, "photos", true).await;
        let a = seed(&pool, "photos/a.jpg", false).await;
        seed(&pool, "photos/b.jpg", false).await;

        let folder_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &["photos"]);
        soft_delete_subtree(&pool, &folder_id).await.expect("delete");

        restore_file(&pool, &a).await.expect("restore");

        assert!(!is_trashed(&pool, "photos").await, "the parent comes back as a shell");
        assert!(!is_trashed(&pool, "photos/a.jpg").await);
        assert!(is_trashed(&pool, "photos/b.jpg").await);
    }

    /// A folder already in the trash keeps its own delete. The later delete
    /// stops at it, so restoring the outer folder leaves it trashed — and
    /// restoring it afterwards still brings its own contents back.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_earlier_delete_keeps_its_own_batch(pool: PgPool) {
        seed(&pool, "work", true).await;
        seed(&pool, "work/archive", true).await;
        seed(&pool, "work/archive/old.pdf", false).await;

        let archive_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &["work/archive"]);
        let work_id = ids::generate_id(ids::DRIVE_FILE_PREFIX, &["work"]);

        soft_delete_subtree(&pool, &archive_id).await.expect("delete archive");
        soft_delete_subtree(&pool, &work_id).await.expect("delete work");

        restore_file(&pool, &work_id).await.expect("restore work");
        assert!(!is_trashed(&pool, "work").await);
        assert!(is_trashed(&pool, "work/archive").await);
        assert!(is_trashed(&pool, "work/archive/old.pdf").await);

        restore_file(&pool, &archive_id).await.expect("restore archive");
        assert!(!is_trashed(&pool, "work/archive").await);
        assert!(
            !is_trashed(&pool, "work/archive/old.pdf").await,
            "the earlier delete's own stamp still identifies its rows"
        );
    }

    #[test]
    fn test_validate_system_path() {
        // System paths should be allowed
        assert!(validate_system_path(".media").is_ok());
        assert!(validate_system_path(".media/ab/file.png").is_ok());
        assert!(validate_system_path(".lake/stream").is_ok());

        // But traversal should still be blocked
        assert!(validate_system_path(".media/../etc/passwd").is_err());
        assert!(validate_system_path("..").is_err());
    }
}
