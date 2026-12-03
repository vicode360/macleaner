import { Channel, invoke } from "@tauri-apps/api/core";
import { showToast, syncAtmosphere, updateChrome, updateConfirmBar } from "./confirm-bar";
import { normalizeMacPath } from "./dom";
import { formatBytes, getCopy } from "./i18n";
import {
  collectSafeTargets,
  isMutating,
  isScanningAny,
  recomputeItemCleanableBytes,
  reconcileSummaryAfterTrash,
  state,
  waitForConfigSaves,
  type CleanedPathItem,
} from "./state";
import type {
  AiConfig,
  AiRefineResult,
  DiskHealth,
  ScanEvent,
  ScanItem,
  ScanSummary,
  SnapshotDeleteResult,
  SnapshotListResult,
  TrashResult,
  UpdateCheckResult,
  UpdateInstallEvent,
} from "./types";

const MAX_AI_BATCH_ITEMS = 8;

export interface AppActionsHooks {
  renderActiveTab: () => void;
  renderSummary: () => void;
  renderItems: () => void;
  updateScanProgress: (text: string) => void;
}

export interface AppActions {
  revealInFinder: (path: string) => Promise<void>;
  refreshDiskHealth: () => Promise<void>;
  refreshFullDiskAccess: () => Promise<void>;
  handleExternalCleanup: (trashedPaths: string[], cleanedItems?: CleanedPathItem[]) => Promise<void>;
  requestCleanSafeTargets: (items?: ScanItem[]) => void;
  refreshSnapshots: (silent: boolean, initialDeferred?: boolean) => Promise<void>;
  executeDeleteSnapshots: (dateTokens: string[]) => Promise<void>;
  runScan: () => Promise<void>;
  executeTrash: (paths: string[]) => Promise<void>;
  ignorePath: (path: string, displayName: string) => Promise<void>;
  checkUpdates: () => Promise<void>;
  installUpdate: () => Promise<void>;
}

export function createAppActions(hooks: AppActionsHooks): AppActions {
  async function revealInFinder(path: string): Promise<void> {
    try {
      await invoke("reveal_in_finder", { path });
    } catch (err) {
      showToast(getCopy(state.language).toasts.revealError(String(err)));
    }
  }

  async function refreshDiskHealth(): Promise<void> {
    try {
      state.diskHealth = await invoke<DiskHealth>("get_disk_health");
    } catch (err) {
      showToast(getCopy(state.language).toasts.diskError(String(err)));
    }
  }

  async function refreshFullDiskAccess(): Promise<void> {
    try {
      const granted = await invoke<boolean>("check_full_disk_access");
      const changed = state.fdaGranted !== granted;
      state.fdaGranted = granted;
      if (changed && state.activeTab === "resumo" && !state.uninstallerSubViewOpen) {
        hooks.renderSummary();
      }
    } catch {
      // Best-effort probe; omit banner if unavailable.
    }
  }

  async function handleExternalCleanup(
    trashedPaths: string[],
    cleanedItems?: CleanedPathItem[],
  ): Promise<void> {
    reconcileSummaryAfterTrash(trashedPaths, cleanedItems);
    await refreshDiskHealth();
    syncAtmosphere();
    updateChrome();
    if (state.activeTab === "resumo" && !state.uninstallerSubViewOpen) {
      hooks.renderSummary();
    } else if (state.activeTab === "itens") {
      hooks.renderItems();
    }
  }

  function requestCleanSafeTargets(items?: ScanItem[]): void {
    const safeTargets = collectSafeTargets(items);
    if (safeTargets.paths.length === 0) {
      return;
    }
    state.pendingConfirm = {
      kind: "trash",
      originTab: state.activeTab,
      isPermanent: false,
      paths: safeTargets.paths,
      getLabel: () =>
        getCopy(state.language).items.confirmTrashSafe(
          safeTargets.paths.length,
          formatBytes(safeTargets.totalBytes, state.language),
        ),
    };
    updateConfirmBar();
  }

  function invalidateStaleSnapshotConfirm(): void {
    if (state.pendingConfirm?.kind !== "snapshot" || isMutating()) {
      return;
    }
    const present = new Set(state.snapshots.map((snap) => snap.dateToken));
    if (state.pendingConfirm.dateTokens.some((token) => !present.has(token))) {
      state.pendingConfirm = null;
      updateConfirmBar();
    }
  }

  async function refreshSnapshots(silent: boolean, initialDeferred = false): Promise<void> {
    if (state.loadingSnapshots && !initialDeferred) {
      return;
    }
    state.loadingSnapshots = true;
    if (!initialDeferred && state.activeTab === "resumo" && !state.uninstallerSubViewOpen) {
      hooks.renderSummary();
    }

    try {
      const result = await invoke<SnapshotListResult>("list_apfs_snapshots");
      state.snapshots = result.snapshots;
      state.snapshotsSupported = result.supported;
      state.snapshotsNote = result.note;
      state.snapshotsLoaded = true;
      if (result.snapshots.length === 0) {
        state.snapshotsExpanded = false;
      }
      invalidateStaleSnapshotConfirm();
    } catch (err) {
      state.snapshotsLoaded = true;
      if (!silent) {
        showToast(getCopy(state.language).toasts.snapshotsLoadError(String(err)));
      }
    } finally {
      state.loadingSnapshots = false;
      if (state.activeTab === "resumo" && !state.uninstallerSubViewOpen) {
        hooks.renderSummary();
      }
    }
  }

  async function executeDeleteSnapshots(dateTokens: string[]): Promise<void> {
    if (isMutating() || isScanningAny() || dateTokens.length === 0) {
      state.pendingConfirm = null;
      updateConfirmBar();
      return;
    }
    state.deletingSnapshots = true;
    hooks.renderActiveTab();

    try {
      const result = await invoke<SnapshotDeleteResult>("delete_apfs_snapshots", { dateTokens });
      await Promise.allSettled([refreshSnapshots(true), refreshDiskHealth()]);

      const toasts = getCopy(state.language).toasts;
      if (result.cancelled && result.deletedTokens.length === 0) {
        showToast(toasts.snapshotsCancelled);
      } else if (result.failed.length > 0 && result.deletedTokens.length === 0) {
        showToast(toasts.snapshotsError(result.failed[0].reason));
      } else if (result.failed.length > 0) {
        showToast(toasts.snapshotsPartial(result.deletedTokens.length, result.failed.length));
      } else if (result.deletedTokens.length > 0) {
        showToast(toasts.snapshotsDeleted(result.deletedTokens.length));
      }
    } catch (err) {
      showToast(getCopy(state.language).toasts.snapshotsError(String(err)));
    } finally {
      state.deletingSnapshots = false;
      state.pendingConfirm = null;
      hooks.renderActiveTab();
    }
  }

  async function runBackgroundAiRefinement(
    unknownItems: ScanItem[],
    generation: number,
  ): Promise<void> {
    const targets = unknownItems.slice(0, MAX_AI_BATCH_ITEMS);
    const requestProvider = state.aiConfig?.provider;
    if (targets.length === 0 || !requestProvider || requestProvider === "disabled") {
      return;
    }
    const requestLang = state.language;
    state.aiRefiningCount = targets.length;
    hooks.renderActiveTab();

    try {
      const result = await invoke<AiRefineResult>("refine_unknown_items_with_ai", {
        items: targets,
      });
      if (
        generation !== state.scanGeneration ||
        !state.summary ||
        state.language !== requestLang ||
        state.aiConfig?.provider !== requestProvider
      ) {
        return;
      }

      if (result.updatedItems.length > 0) {
        const updatedByPath = new Map(
          result.updatedItems.map((u) => [normalizeMacPath(u.path), u]),
        );
        const mergedItems: ScanItem[] = state.summary.items.map((existing) => {
          const refined = updatedByPath.get(normalizeMacPath(existing.path));
          if (!refined) {
            return existing;
          }
          const refinedSubByPath = new Map(
            refined.subitems.map((sub) => [normalizeMacPath(sub.path), sub]),
          );
          const merged: ScanItem = {
            ...existing,
            risk: refined.risk,
            reason: refined.reason,
            aiClassified: refined.aiClassified,
            selected: refined.selected,
            subitems: existing.subitems.map((sub) => {
              const refinedSub = refinedSubByPath.get(normalizeMacPath(sub.path));
              return refinedSub
                ? {
                    ...sub,
                    risk: refinedSub.risk,
                    reason: refinedSub.reason,
                    safeToClean: refinedSub.safeToClean,
                  }
                : sub;
            }),
            cleanableBytes: 0,
          };
          merged.cleanableBytes = recomputeItemCleanableBytes(merged);
          return merged;
        });

        state.summary = {
          ...state.summary,
          items: mergedItems,
          itemCount: mergedItems.length,
          totalBytes: mergedItems.reduce((sum, item) => sum + item.sizeBytes, 0),
          safeBytes: mergedItems.reduce((sum, item) => sum + item.cleanableBytes, 0),
          aiAvailable: state.summary.aiAvailable || result.aiAvailable,
        };
      } else if (result.aiAvailable) {
        state.summary = { ...state.summary, aiAvailable: true };
      }
    } catch {
      // Background AI refinement is best-effort and non-blocking.
    } finally {
      if (generation === state.scanGeneration) {
        state.aiRefiningCount = 0;
        hooks.renderActiveTab();
      }
    }
  }

  async function runScan(): Promise<void> {
    if (isScanningAny() || isMutating()) {
      return;
    }
    const copy = getCopy(state.language);
    state.scanGeneration += 1;
    const generation = state.scanGeneration;
    state.aiRefiningCount = 0;
    state.scanning = true;
    state.scanProgressText = copy.summary.startingScan;
    state.pendingConfirm = null;
    hooks.renderActiveTab();

    const channel = new Channel<ScanEvent>();
    channel.onmessage = (msg) => {
      if (msg.event === "progress") {
        state.scanProgressText = /^(?:IA|AI) \(/.test(msg.data.currentPath)
          ? msg.data.currentPath
          : getCopy(state.language).summary.scanningPath(msg.data.currentPath);
        hooks.updateScanProgress(state.scanProgressText);
      }
    };

    let completedSummary: ScanSummary | null = null;
    try {
      await waitForConfigSaves();
      const summary = await invoke<ScanSummary>("scan_system", {
        minMb: state.aiConfig?.minMb ?? null,
        onEvent: channel,
      });
      completedSummary = summary;
      state.summary = summary;
      const validIds = new Set(summary.items.map((item) => item.id));
      for (const id of state.expandedItemIds) {
        if (!validIds.has(id)) {
          state.expandedItemIds.delete(id);
        }
      }
      if (state.highlightedItemId && !validIds.has(state.highlightedItemId)) {
        state.highlightedItemId = null;
      }

      const [diskResult, configResult, snapshotResult] = await Promise.allSettled([
        invoke<DiskHealth>("get_disk_health"),
        invoke<AiConfig>("get_ai_config"),
        invoke<SnapshotListResult>("list_apfs_snapshots"),
      ]);
      if (diskResult.status === "fulfilled") {
        state.diskHealth = diskResult.value;
      }
      if (configResult.status === "fulfilled") {
        state.aiConfig = configResult.value;
        state.language = configResult.value.language;
      }
      if (snapshotResult.status === "fulfilled") {
        state.snapshots = snapshotResult.value.snapshots;
        state.snapshotsSupported = snapshotResult.value.supported;
        state.snapshotsNote = snapshotResult.value.note;
        state.snapshotsLoaded = true;
      }
      showToast(
        getCopy(state.language).toasts.scanComplete(formatBytes(summary.totalBytes, state.language)),
      );
    } catch (err) {
      showToast(getCopy(state.language).toasts.scanFailed(String(err)));
    } finally {
      state.scanning = false;
      state.scanProgressText = "";
      hooks.renderActiveTab();
    }

    if (completedSummary && state.aiConfig && state.aiConfig.provider !== "disabled") {
      const unknownItems = completedSummary.items.filter(
        (item) => item.ruleId === null && !item.aiClassified && !item.isOrphanApp,
      );
      if (unknownItems.length > 0) {
        void runBackgroundAiRefinement(unknownItems, generation);
      }
    }
  }

  async function executeTrash(paths: string[]): Promise<void> {
    if (isMutating() || isScanningAny() || paths.length === 0) {
      state.pendingConfirm = null;
      updateConfirmBar();
      return;
    }
    state.trashing = true;
    hooks.renderActiveTab();

    try {
      const result = await invoke<TrashResult>("trash_items", { paths });
      reconcileSummaryAfterTrash(result.trashedPaths);
      await refreshDiskHealth();

      const toasts = getCopy(state.language).toasts;
      if (result.failedPaths.length > 0 && result.trashedPaths.length === 0) {
        showToast(toasts.trashNoneMoved(result.failedPaths[0].reason));
      } else if (result.failedPaths.length > 0) {
        showToast(toasts.trashPartial(result.trashedPaths.length, result.failedPaths.length));
      } else {
        showToast(toasts.trashMoved(formatBytes(result.freedBytes, state.language)));
      }
    } catch (err) {
      showToast(getCopy(state.language).toasts.trashError(String(err)));
    } finally {
      state.trashing = false;
      state.pendingConfirm = null;
      hooks.renderActiveTab();
    }
  }

  async function ignorePath(path: string, displayName: string): Promise<void> {
    try {
      const saved = await invoke<AiConfig>("add_ignored_path", { path });
      state.aiConfig = saved;
      if (state.settingsDraft) {
        state.settingsDraft.ignoredPaths = [...saved.ignoredPaths];
      }
      if (state.summary) {
        const remaining = state.summary.items.filter((item) => item.path !== path);
        for (const item of state.summary.items) {
          if (item.path === path) {
            state.expandedItemIds.delete(item.id);
            if (state.highlightedItemId === item.id) {
              state.highlightedItemId = null;
            }
          }
        }
        state.summary = {
          ...state.summary,
          items: remaining,
          itemCount: remaining.length,
          totalBytes: remaining.reduce((sum, item) => sum + item.sizeBytes, 0),
          safeBytes: remaining.reduce((sum, item) => sum + item.cleanableBytes, 0),
        };
      }
      if (state.pendingConfirm?.kind === "trash" && !isMutating()) {
        const ignoredNorm = normalizeMacPath(path);
        const referencesIgnored = state.pendingConfirm.paths.some((p) => {
          const pNorm = normalizeMacPath(p);
          return (
            pNorm === ignoredNorm ||
            pNorm.startsWith(`${ignoredNorm}/`) ||
            ignoredNorm.startsWith(`${pNorm}/`)
          );
        });
        if (referencesIgnored) {
          state.pendingConfirm = null;
          updateConfirmBar();
        }
      }
      showToast(getCopy(state.language).toasts.pathIgnored(displayName));
      hooks.renderActiveTab();
    } catch (err) {
      showToast(getCopy(state.language).toasts.ignoreError(String(err)));
    }
  }

  async function checkUpdates(): Promise<void> {
    if (state.checkingUpdate || state.installingUpdate) {
      return;
    }
    state.checkingUpdate = true;
    hooks.renderActiveTab();

    try {
      const result = await invoke<UpdateCheckResult>("check_for_updates");
      state.updateResult = result;
      const toasts = getCopy(state.language).toasts;
      if (result.updateAvailable && result.latestVersion) {
        showToast(toasts.updateAvailable(result.latestVersion, result.currentVersion));
      } else if (result.latestVersion) {
        showToast(toasts.updateLatest(result.currentVersion));
      } else {
        showToast(result.message);
      }
    } catch (err) {
      showToast(getCopy(state.language).toasts.updateError(String(err)));
    } finally {
      state.checkingUpdate = false;
      hooks.renderActiveTab();
    }
  }

  async function installUpdate(): Promise<void> {
    if (state.installingUpdate || state.checkingUpdate) {
      return;
    }
    const copy = getCopy(state.language);
    state.installingUpdate = true;
    state.updateProgressText = copy.header.installingUpdate;
    updateChrome();
    showToast(copy.toasts.updateInstalling);

    const channel = new Channel<UpdateInstallEvent>();
    channel.onmessage = (msg) => {
      const activeCopy = getCopy(state.language);
      if (msg.event === "downloading") {
        if (msg.data.totalBytes && msg.data.totalBytes > 0) {
          const pct = Math.min(
            100,
            Math.round((msg.data.downloadedBytes / msg.data.totalBytes) * 100),
          );
          state.updateProgressText = activeCopy.header.downloadingPct(pct);
        } else {
          state.updateProgressText = activeCopy.header.installingUpdate;
        }
        updateChrome();
      } else if (msg.event === "installing") {
        state.updateProgressText = activeCopy.header.installingUpdate;
        updateChrome();
      } else if (msg.event === "restarting") {
        showToast(activeCopy.toasts.updateRestarting);
      }
    };

    try {
      await invoke("install_update", { onEvent: channel });
    } catch (err) {
      showToast(getCopy(state.language).toasts.updateError(String(err)));
    } finally {
      state.installingUpdate = false;
      state.updateProgressText = "";
      updateChrome();
    }
  }

  return {
    revealInFinder,
    refreshDiskHealth,
    refreshFullDiskAccess,
    handleExternalCleanup,
    requestCleanSafeTargets,
    refreshSnapshots,
    executeDeleteSnapshots,
    runScan,
    executeTrash,
    ignorePath,
    checkUpdates,
    installUpdate,
  };
}
