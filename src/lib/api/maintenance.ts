import { invoke } from '@tauri-apps/api/core';
import type { CacheClearReport, StorageUsage } from './types';

export function getStorageUsage(): Promise<StorageUsage> {
  return invoke<StorageUsage>('get_storage_usage');
}

export function clearScreenshots(): Promise<number> {
  return invoke<number>('clear_screenshots');
}

export function vacuumDatabase(): Promise<number> {
  return invoke<number>('vacuum_database');
}

export function clearCaches(): Promise<CacheClearReport> {
  return invoke<CacheClearReport>('clear_caches');
}
