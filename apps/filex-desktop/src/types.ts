export type EntryKind = 'file' | 'directory' | 'symlink';

export type SortBy = 'relevance' | 'size_desc' | 'size_asc' | 'modified_desc' | 'name_asc';

export type ViewMode = 'search' | 'apps' | 'storage';

export interface SearchQuery {
  raw: string;
  limit: number;
  sort_by: SortBy;
}

export interface SearchHit {
  id: number;
  name: string;
  path: string;
  parent_path: string;
  kind: EntryKind;
  size: number;
  direct_children: number;
  descendant_count: number;
  modified_unix_ms: number | null;
  extension: string | null;
  score: number;
  parent_size_ratio: number;
}

export interface SearchResponse {
  hits: SearchHit[];
  total_matched: number;
  elapsed_us: number;
  indexed_entries: number;
}

export interface IndexStats {
  roots: string[];
  scanner_backend: string;
  total_entries: number;
  total_files: number;
  total_dirs: number;
  total_size: number;
  scan_duration_ms: number;
  last_updated_unix_ms: number;
}

export interface DiskVolumeInfo {
  name: string;
  mount_point: string;
  file_system: string;
  total_bytes: number;
  available_bytes: number;
  used_bytes: number;
}

export interface StorageNode {
  id: number;
  name: string;
  path: string;
  kind: EntryKind;
  size: number;
  share_of_parent: number;
  file_count: number;
  dir_count: number;
}

export interface StorageOverview {
  current_path: string;
  parent_path: string | null;
  total_size: number;
  children: StorageNode[];
  disks: DiskVolumeInfo[];
}

export type AppKeyFileRole = 'executable' | 'uninstaller' | 'install_dir' | 'data_dir' | 'shortcut';

export interface AppKeyFile {
  role: AppKeyFileRole;
  label: string;
  path: string;
  size: number | null;
  exists: boolean;
  command_args: string | null;
}

export interface InstalledApp {
  id: string;
  name: string;
  publisher: string | null;
  version: string | null;
  install_date: string | null;
  install_location: string | null;
  executable_path: string | null;
  uninstall_command: string | null;
  quiet_uninstall_command: string | null;
  uninstaller_path: string | null;
  registry_key_path: string | null;
  install_size: number | null;
  is_portable: boolean;
  has_uninstaller: boolean;
  source: string;
  key_files: AppKeyFile[];
}

export interface FilePreview {
  path: string;
  kind: 'text' | 'image' | 'binary' | 'directory' | string;
  language: string | null;
  content: string;
  truncated: boolean;
  total_bytes: number;
  line_count: number;
}

export interface CacheHotspot {
  id: number;
  name: string;
  path: string;
  category: string;
  size: number;
  file_count: number;
}

export interface DuplicateFileItem {
  path: string;
  name: string;
  parent_path: string;
  modified_unix_ms: number | null;
}

export interface DuplicateGroup {
  hash_prefix: string;
  size: number;
  wasted_bytes: number;
  files: DuplicateFileItem[];
}

export interface SpaceKillersReport {
  largest_files: StorageNode[];
  cache_hotspots: CacheHotspot[];
  duplicate_groups: DuplicateGroup[];
  total_cache_bytes: number;
  total_duplicate_wasted_bytes: number;
  scanned_candidates: number;
  elapsed_ms: number;
}

export interface SuggestedRoot {
  label: string;
  path: string;
}

export interface WatcherStatus {
  active: boolean;
  backend: string;
  watched_roots: string[];
  events_applied: number;
  last_event_unix_ms: number | null;
}

export interface RuntimeStatus {
  mode: 'service-ipc' | 'embedded' | string;
  ipc_endpoint: string;
  service_connected: boolean;
  watcher: WatcherStatus;
  pinned: boolean;
  auto_hide_on_blur: boolean;
  autostart_enabled?: boolean;
  index_all_volumes?: boolean;
  background_deep_index?: boolean;
  index_heavy_dirs?: boolean;
  persist_index_snapshot?: boolean;
  snapshot_size_bytes?: number | null;
  snapshot_saved_unix_ms?: number | null;
  loaded_from_snapshot?: boolean;
  background_scan_status?: string | null;
  service_bundled?: boolean;
  service_installed?: boolean;
  config_dir?: string | null;
  active_shortcut: string | null;
  active_shortcut_preset?: string | null;
  indexing_initial?: boolean;
  indexing_deep?: boolean;
  app_version?: string;
}

export interface ShortcutUpdateResult {
  preset: string;
  label: string;
}

export interface UpdateInfo {
  current_version: string;
  available: boolean;
  latest_version: string | null;
  notes: string | null;
  pub_date: string | null;
}

export interface UpdateProgressPayload {
  stage: 'downloading' | 'installing' | 'restarting' | string;
  downloaded: number;
  total: number | null;
  percent: number | null;
}

export type ActionKind =
  | 'open'
  | 'reveal_in_folder'
  | 'run_as_admin'
  | 'uninstall'
  | 'copy_path'
  | 'inspect_storage'
  | 'copy_text'
  | 'switch_view'
  | 'reindex'
  | 'toggle_pin'
  | 'inspect_app';

export interface CommandItem {
  id: string;
  provider: string;
  title: string;
  subtitle: string;
  badge: string;
  action_kind: ActionKind;
  action_target: string;
  copy_text: string | null;
  score: number;
}
