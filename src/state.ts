import { invoke } from "@tauri-apps/api/core";
import { normalizeMacPath } from "./dom";
import type {
  AiConfig,
  ApfsSnapshot,
  AppLanguage,
  DiskHealth,
  RiskLevel,
  ScanItem,
  ScanSummary,
  StorageCategoryKey,
  UpdateCheckResult,
  UserRulesStatus,
} from "./types";

export type TabId = "resumo" | "itens" | "ajustes";
export type RiskFilter = "todos" | RiskLevel | "orphan";
export type SortMode = "largest" | "oldest" | "safest";
export type ThemeMode = "system" | "light" | "dark";

export interface CleanedPathItem {
  path: string;
  freedBytes: number;
}

export interface SubPanelConfirmRequest {
  isPermanent: boolean;
  getLabel: () => string;
  getActionLabel: (inProgress: boolean) => string;
  onConfirm: () => Promise<void>;
}

export type PendingConfirmAction =
  | {
      kind: "trash";
      originTab: TabId;
      isPermanent: false;
      paths: string[];
      getLabel: () => string;
    }
  | {
      kind: "snapshot";
      originTab: TabId;
      isPermanent: true;
      dateTokens: string[];
      getLabel: () => string;
    }
  | {
      kind: "dev";
      originTab: "ajustes";
      isPermanent: boolean;
      getLabel: () => string;
      getActionLabel: (inProgress: boolean) => string;
      onConfirm: () => Promise<void>;
    }
  | {
      kind: "uninstaller";
      originTab: "resumo";
      isPermanent: boolean;
      getLabel: () => string;
      getActionLabel: (inProgress: boolean) => string;
      onConfirm: () => Promise<void>;
    };

export interface AppViewState {
  activeTab: TabId;
  appVersion: string;
  theme: ThemeMode;
  language: AppLanguage;
  languageSeq: number;
  updateResult: UpdateCheckResult | null;
  checkingUpdate: boolean;
  installingUpdate: boolean;
  updateProgressText: string;
  diskHealth: DiskHealth | null;
  fdaGranted: boolean | null;
  fdaDismissed: boolean;
  summary: ScanSummary | null;
  snapshots: ApfsSnapshot[];
  snapshotsLoaded: boolean;
  snapshotsSupported: boolean;
  snapshotsNote: string | null;
  loadingSnapshots: boolean;
  deletingSnapshots: boolean;
  snapshotsExpanded: boolean;
  autostartEnabled: boolean;
  updatingAutostart: boolean;
  aiConfig: AiConfig | null;
  settingsDraft: AiConfig | null;
  installedOllamaModels: string[];
  expandedItemIds: Set<string>;
  scanning: boolean;
  scanProgressText: string;
  scanGeneration: number;
  aiRefiningCount: number;
  trashing: boolean;
  riskFilter: RiskFilter;
  categoryFilter: StorageCategoryKey | null;
  searchQuery: string;
  sortBy: SortMode;
  highlightedItemId: string | null;
  pendingConfirm: PendingConfirmAction | null;
  settingsError: string | null;
  detectingModels: boolean;
  savingSettings: boolean;
  devSubViewOpen: boolean;
  uninstallerSubViewOpen: boolean;
  settingsAiAccordionOpen: boolean;
  settingsIgnoredAccordionOpen: boolean;
  settingsRulesLogsAccordionOpen: boolean;
  userRulesStatus: UserRulesStatus | null;
  openingUserRules: boolean;
  reloadingUserRules: boolean;
  openingLogs: boolean;
}

const FDA_DISMISSED_KEY = "macleaner.fdaDismissed";
const THEME_STORAGE_KEY = "macleaner.theme";

function readFdaDismissed(): boolean {
  try {
    return window.localStorage.getItem(FDA_DISMISSED_KEY) === "1";
  } catch {
    return false;
  }
}

function readSavedTheme(): ThemeMode {
  try {
    const raw = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (raw === "light" || raw === "dark" || raw === "system") {
      return raw;
    }
    return "system";
  } catch {
    return "system";
  }
}

export function applyTheme(mode: ThemeMode): void {
  document.documentElement.dataset.theme = mode;
}

export function setThemeMode(mode: ThemeMode): void {
  state.theme = mode;
  applyTheme(mode);
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, mode);
  } catch {
    // Ignore storage unavailability.
  }
}

export function dismissFdaBanner(): void {
  state.fdaDismissed = true;
  try {
    window.localStorage.setItem(FDA_DISMISSED_KEY, "1");
  } catch {
    // Ignore storage unavailability.
  }
}

export const state: AppViewState = {
  activeTab: "resumo",
  appVersion: "0.4.2",
  theme: readSavedTheme(),
  language: "en",
  languageSeq: 0,
  updateResult: null,
  checkingUpdate: false,
  installingUpdate: false,
  updateProgressText: "",
  diskHealth: null,
  fdaGranted: null,
  fdaDismissed: readFdaDismissed(),
  summary: null,
  snapshots: [],
  snapshotsLoaded: false,
  snapshotsSupported: true,
  snapshotsNote: null,
  loadingSnapshots: false,
  deletingSnapshots: false,
  snapshotsExpanded: false,
  autostartEnabled: false,
  updatingAutostart: false,
  aiConfig: null,
  settingsDraft: null,
  installedOllamaModels: [],
  expandedItemIds: new Set<string>(),
  scanning: false,
  scanProgressText: "",
  scanGeneration: 0,
  aiRefiningCount: 0,
  trashing: false,
  riskFilter: "todos",
  categoryFilter: null,
  searchQuery: "",
  sortBy: "largest",
  highlightedItemId: null,
  pendingConfirm: null,
  settingsError: null,
  detectingModels: false,
  savingSettings: false,
  devSubViewOpen: false,
  uninstallerSubViewOpen: false,
  settingsAiAccordionOpen: false,
  settingsIgnoredAccordionOpen: false,
  settingsRulesLogsAccordionOpen: false,
  userRulesStatus: null,
  openingUserRules: false,
  reloadingUserRules: false,
  openingLogs: false,
};

export const tabScrollTop: Record<TabId, number> = {
  resumo: 0,
  itens: 0,
  ajustes: 0,
};

export const subViewScrollTop = {
  dev: 0,
  uninstaller: 0,
};

export interface BusyStateHooks {
  isDevBusy: () => boolean;
  isDevScanning: () => boolean;
  isUninstallerBusy: () => boolean;
  isUninstallerLoading: () => boolean;
}

let busyHooks: BusyStateHooks = {
  isDevBusy: () => false,
  isDevScanning: () => false,
  isUninstallerBusy: () => false,
  isUninstallerLoading: () => false,
};

export function registerBusyHooks(hooks: BusyStateHooks): void {
  busyHooks = hooks;
}

export function getBusyHooks(): BusyStateHooks {
  return busyHooks;
}

export function isMutating(): boolean {
  return (
    state.trashing ||
    state.deletingSnapshots ||
    busyHooks.isDevBusy() ||
    busyHooks.isUninstallerBusy()
  );
}

export function isScanningAny(): boolean {
  return state.scanning || busyHooks.isDevScanning() || busyHooks.isUninstallerLoading();
}

export function sanitizeAiConfigForSave(cfg: AiConfig): AiConfig {
  const { devProjectRoots: _roots, devRootsInitialized: _init, ...clean } = cfg;
  return {
    ...clean,
    scanProfile: clean.scanProfile ?? "full",
  };
}

let configSaveQueue: Promise<void> = Promise.resolve();

export function enqueueConfigSave(patch: (base: AiConfig) => AiConfig): Promise<AiConfig> {
  const task = configSaveQueue.then(async () => {
    if (!state.aiConfig) {
      throw new Error("Settings not loaded");
    }
    const next = sanitizeAiConfigForSave(patch(state.aiConfig));
    const saved = await invoke<AiConfig>("set_ai_config", { config: next });
    state.aiConfig = saved;
    return saved;
  });
  configSaveQueue = task.then(
    () => undefined,
    () => undefined,
  );
  return task;
}

export function waitForConfigSaves(): Promise<void> {
  return configSaveQueue;
}

export function recomputeItemCleanableBytes(item: ScanItem): number {
  const hasHighSub = item.subitems.some((sub) => sub.risk === "alto");
  if (item.risk === "baixo" && !hasHighSub) {
    return item.sizeBytes;
  }
  return item.subitems
    .filter((sub) => sub.safeToClean)
    .reduce((sum, sub) => sum + sub.sizeBytes, 0);
}

export function collectSafeTargets(items?: ScanItem[]): { paths: string[]; totalBytes: number } {
  const list = items ?? state.summary?.items ?? [];
  if (list.length === 0) {
    return { paths: [], totalBytes: 0 };
  }
  const paths: string[] = [];
  let totalBytes = 0;

  for (const item of list) {
    const hasHighSub = item.subitems.some((sub) => sub.risk === "alto");
    if (item.risk === "baixo" && !hasHighSub) {
      paths.push(item.path);
      totalBytes += item.sizeBytes;
      continue;
    }

    for (const sub of item.subitems) {
      if (sub.safeToClean) {
        paths.push(sub.path);
        totalBytes += sub.sizeBytes;
      }
    }
  }

  return { paths, totalBytes };
}

function isRemovedOrCovered(candidateNorm: string, removedNorms: string[]): boolean {
  for (const removed of removedNorms) {
    if (candidateNorm === removed || candidateNorm.startsWith(`${removed}/`)) {
      return true;
    }
  }
  return false;
}

export function reconcileSummaryAfterTrash(
  trashedPaths: string[],
  cleanedItems?: CleanedPathItem[],
): void {
  if (!state.summary) {
    return;
  }
  const entryMap = new Map<string, number>();
  if (cleanedItems) {
    for (const item of cleanedItems) {
      const norm = normalizeMacPath(item.path);
      if (!norm) {
        continue;
      }
      const bytes = Number.isFinite(item.freedBytes) && item.freedBytes > 0 ? item.freedBytes : 0;
      entryMap.set(norm, (entryMap.get(norm) ?? 0) + bytes);
    }
  }
  for (const rawPath of trashedPaths) {
    const norm = normalizeMacPath(rawPath);
    if (norm && !entryMap.has(norm)) {
      entryMap.set(norm, 0);
    }
  }
  if (entryMap.size === 0) {
    return;
  }

  const removedNorms = Array.from(entryMap.keys());
  const removedEntries = Array.from(entryMap.entries()).map(([norm, freedBytes]) => ({
    norm,
    freedBytes,
  }));
  const updatedItems: ScanItem[] = [];

  for (const item of state.summary.items) {
    const itemNorm = normalizeMacPath(item.path);
    if (isRemovedOrCovered(itemNorm, removedNorms)) {
      state.expandedItemIds.delete(item.id);
      if (state.highlightedItemId === item.id) {
        state.highlightedItemId = null;
      }
      continue;
    }

    const remainingSubs: ScanItem["subitems"] = [];
    const matchedSubNorms: string[] = [];
    let removedBytesFromSubs = 0;
    let removedSubFiles = 0;

    for (const sub of item.subitems) {
      const subNorm = normalizeMacPath(sub.path);
      if (isRemovedOrCovered(subNorm, removedNorms)) {
        removedBytesFromSubs += sub.sizeBytes;
        removedSubFiles += sub.fileCount;
        matchedSubNorms.push(subNorm);
        continue;
      }

      let childFreed = 0;
      for (const entry of removedEntries) {
        if (entry.norm.startsWith(`${subNorm}/`) && entry.freedBytes > 0) {
          childFreed += entry.freedBytes;
        }
      }

      if (childFreed > 0) {
        matchedSubNorms.push(subNorm);
        const nextSubSize = Math.max(0, sub.sizeBytes - childFreed);
        removedBytesFromSubs += sub.sizeBytes - nextSubSize;
        if (nextSubSize === 0) {
          removedSubFiles += sub.fileCount;
          continue;
        }
        remainingSubs.push({
          ...sub,
          sizeBytes: nextSubSize,
        });
      } else {
        remainingSubs.push(sub);
      }
    }

    let unmatchedChildFreed = 0;
    for (const entry of removedEntries) {
      if (
        entry.norm.startsWith(`${itemNorm}/`) &&
        entry.freedBytes > 0 &&
        !isRemovedOrCovered(entry.norm, matchedSubNorms)
      ) {
        unmatchedChildFreed += entry.freedBytes;
      }
    }

    const totalRemovedBytes = removedBytesFromSubs + unmatchedChildFreed;
    const nextSize = Math.max(0, item.sizeBytes - totalRemovedBytes);
    if (nextSize === 0 && remainingSubs.length === 0 && totalRemovedBytes > 0) {
      state.expandedItemIds.delete(item.id);
      if (state.highlightedItemId === item.id) {
        state.highlightedItemId = null;
      }
      continue;
    }

    const nextItem: ScanItem = {
      ...item,
      sizeBytes: nextSize,
      fileCount: Math.max(0, item.fileCount - removedSubFiles),
      subitems: remainingSubs,
      cleanableBytes: 0,
    };
    nextItem.cleanableBytes = recomputeItemCleanableBytes(nextItem);
    updatedItems.push(nextItem);
  }

  updatedItems.sort((a, b) => b.sizeBytes - a.sizeBytes || a.name.localeCompare(b.name));

  state.summary = {
    ...state.summary,
    items: updatedItems,
    itemCount: updatedItems.length,
    totalBytes: updatedItems.reduce((sum, item) => sum + item.sizeBytes, 0),
    safeBytes: updatedItems.reduce((sum, item) => sum + item.cleanableBytes, 0),
  };
}
