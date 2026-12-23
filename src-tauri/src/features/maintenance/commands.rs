use std::collections::BTreeMap;
use std::sync::Arc;

use tauri::State;
use tokio::sync::RwLock;

use crate::error::AppError;
use crate::features::with_repo;
use crate::models::{CacheClearReport, StorageUsage};
use crate::AppState;

/// Delete rows whose parent is gone, across every project-keyed table
/// (T15). Returns per-table deleted counts.
#[tauri::command]
pub async fn cleanup_orphans(
    state: State<'_, Arc<RwLock<AppState>>>,
) -> Result<BTreeMap<String, u64>, AppError> {
    with_repo(&state, move |repo| repo.cleanup_orphans()).await
}

/// Disk footprint of the database, HTML spool and screenshots plus cache and
/// row counts, used by the Storage section in Settings.
#[tauri::command]
pub async fn get_storage_usage(
    state: State<'_, Arc<RwLock<AppState>>>,
) -> Result<StorageUsage, AppError> {
    with_repo(&state, |repo| repo.storage_usage()).await
}

/// Drops every stored screenshot BLOB and returns how many were deleted.
#[tauri::command]
pub async fn clear_screenshots(state: State<'_, Arc<RwLock<AppState>>>) -> Result<u64, AppError> {
    with_repo(&state, |repo| repo.clear_screenshots()).await
}

/// Runs `VACUUM` and returns the bytes freed on disk.
#[tauri::command]
pub async fn vacuum_database(state: State<'_, Arc<RwLock<AppState>>>) -> Result<u64, AppError> {
    with_repo(&state, |repo| repo.vacuum_database()).await
}

/// Clears the in-memory results cache and the persisted PageSpeed/CrUX caches.
#[tauri::command]
pub async fn clear_caches(
    state: State<'_, Arc<RwLock<AppState>>>,
) -> Result<CacheClearReport, AppError> {
    with_repo(&state, |repo| repo.clear_caches()).await
}
