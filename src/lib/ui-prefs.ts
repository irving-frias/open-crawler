/**
 * Persisted UI preferences that are not part of the crawl/settings payload
 * (UI-013). Kept in `localStorage` so they survive reloads and are shared by
 * every project window of the same app.
 */

const SIDEBAR_KEY = 'sidebar.collapsed';

export function loadSidebarCollapsed(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_KEY) === '1';
  } catch {
    return false;
  }
}

export function saveSidebarCollapsed(collapsed: boolean): void {
  try {
    localStorage.setItem(SIDEBAR_KEY, collapsed ? '1' : '0');
  } catch {
    // Storage unavailable (private mode/quota): the UI still works in-memory.
  }
}
