import { Channel, invoke } from "@tauri-apps/api/core";
import {
  AppWindow,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  FolderOpen,
  PackageX,
  Search,
  Trash2,
  X,
} from "lucide";
import {
  basenameOf,
  createEmptyState,
  createSearchSortBar,
  createSkeletonList,
  el,
  icon,
  normalizeMacPath,
  shortenHomePath,
  type SearchSortBar,
} from "./dom";
import { createDustBar } from "./dust-bar";
import { formatBytes, getCopy } from "./i18n";
import type { CleanedPathItem, SubPanelConfirmRequest } from "./state";
import type {
  AppLeftover,
  AppLanguage,
  AppSizeUpdate,
  InstalledAppEntry,
  UninstallerEvent,
  UninstallResult,
} from "./types";

type AppSort = "largest" | "name";
export type UninstallerConfirmRequest = SubPanelConfirmRequest;

export interface UninstallerPanelDeps {
  container: HTMLElement;
  isVisible: () => boolean;
  getLanguage: () => AppLanguage;
  isGlobalBusy: () => boolean;
  requestConfirm: (req: UninstallerConfirmRequest) => void;
  clearConfirm: (force?: boolean) => void;
  showToast: (message: string) => void;
  revealInFinder: (path: string) => Promise<void>;
  onStateChange: () => void;
  onUninstalled: (trashedPaths: string[], cleanedItems?: CleanedPathItem[]) => Promise<void>;
}

export interface UninstallerPanelController {
  activate: () => void;
  deactivate: () => void;
  refresh: () => void;
  render: () => void;
  isBusy: () => boolean;
  isLoading: () => boolean;
  focusSearch: () => void;
  handleSearchEscape: () => boolean;
}

interface UninstallerPanelState {
  apps: InstalledAppEntry[];
  loaded: boolean;
  loading: boolean;
  streaming: boolean;
  error: string | null;
  mutating: boolean;
  searchQuery: string;
  sortBy: AppSort;
  expandedAppIds: Set<string>;
  selectedLeftovers: Map<string, Set<string>>;
  rowErrors: Map<string, string>;
}

interface UninstallerShell {
  controls: HTMLElement;
  searchBar: SearchSortBar<AppSort>;
  summaryStrip: HTMLElement;
  listHost: HTMLElement;
}

interface RenderedAppRowRefs {
  appId: string;
  sizeSlot: HTMLElement;
  dustFill: HTMLElement | null;
  leftoverMetaEl: HTMLElement;
  appBundleSizeEl: HTMLElement | null;
  leftoverSizeEls: Map<string, HTMLElement>;
  trashBtn: HTMLButtonElement | null;
  trashBtnLabel: Text | null;
}

function formatVersionPill(rawVersion: string): string {
  const trimmed = rawVersion.trim();
  if (!trimmed) {
    return "";
  }
  return trimmed.startsWith("v") || trimmed.startsWith("V") ? trimmed : `v${trimmed}`;
}

function createSizePendingPill(label: string): HTMLElement {
  const pill = el("span", "uninstaller-size-pending");
  pill.setAttribute("aria-label", label);
  pill.title = label;
  return pill;
}

function createAppIconSlot(app: InstalledAppEntry): HTMLElement {
  const slot = el("span", "app-icon-slot");
  slot.setAttribute("aria-hidden", "true");

  const showFallback = (): void => {
    slot.classList.add("is-fallback");
    slot.replaceChildren(icon(AppWindow, 15));
  };

  if (!app.iconId) {
    showFallback();
    return slot;
  }

  const img = el("img", "app-icon-img");
  img.src = `appicon://localhost/${encodeURIComponent(app.iconId)}`;
  img.alt = "";
  img.loading = "lazy";
  img.addEventListener("error", () => {
    showFallback();
  });
  slot.append(img);
  return slot;
}

export function createUninstallerPanel(deps: UninstallerPanelDeps): UninstallerPanelController {
  const panelState: UninstallerPanelState = {
    apps: [],
    loaded: false,
    loading: false,
    streaming: false,
    error: null,
    mutating: false,
    searchQuery: "",
    sortBy: "largest",
    expandedAppIds: new Set<string>(),
    selectedLeftovers: new Map<string, Set<string>>(),
    rowErrors: new Map<string, string>(),
  };

  let shell: UninstallerShell | null = null;
  let savedScrollTop = 0;
  let streamGen = 0;
  let renderedRowRefs = new Map<string, RenderedAppRowRefs>();

  function isBusy(): boolean {
    return panelState.mutating;
  }

  function isLoading(): boolean {
    return panelState.loading || panelState.streaming;
  }

  function isActionDisabled(): boolean {
    return deps.isGlobalBusy() || panelState.mutating;
  }

  function clearPendingConfirmSafe(): void {
    if (!panelState.mutating && !deps.isGlobalBusy()) {
      deps.clearConfirm();
    }
  }

  function notify(): void {
    deps.onStateChange();
    if (deps.isVisible()) {
      render();
    }
  }

  function initLeftoverSelections(apps: InstalledAppEntry[]): void {
    const nextMap = new Map<string, Set<string>>();
    const validIds = new Set<string>();
    for (const app of apps) {
      validIds.add(app.id);
      const selected = new Set<string>();
      for (const leftover of app.leftovers) {
        if (leftover.selectedByDefault) {
          selected.add(leftover.id);
        }
      }
      nextMap.set(app.id, selected);
    }
    panelState.selectedLeftovers = nextMap;
    for (const expandedId of panelState.expandedAppIds) {
      if (!validIds.has(expandedId)) {
        panelState.expandedAppIds.delete(expandedId);
      }
    }
    for (const errorAppId of panelState.rowErrors.keys()) {
      if (!validIds.has(errorAppId)) {
        panelState.rowErrors.delete(errorAppId);
      }
    }
  }

  function getSelectedSet(app: InstalledAppEntry): Set<string> {
    let set = panelState.selectedLeftovers.get(app.id);
    if (!set) {
      set = new Set(app.leftovers.filter((l) => l.selectedByDefault).map((l) => l.id));
      panelState.selectedLeftovers.set(app.id, set);
    }
    return set;
  }

  function computeSelectedTotalBytes(app: InstalledAppEntry): number {
    const selectedSet = getSelectedSet(app);
    let total = app.appSizeBytes;
    for (const leftover of app.leftovers) {
      if (selectedSet.has(leftover.id)) {
        total += leftover.sizeBytes;
      }
    }
    return total;
  }

  function formatLeftoverMeta(app: InstalledAppEntry, lang: AppLanguage): string {
    const uCopy = getCopy(lang).uninstaller;
    if (app.leftovers.length === 0) {
      return uCopy.appOnly;
    }
    if (app.sizesPending) {
      return uCopy.leftoversCountOnly(app.leftovers.length);
    }
    return uCopy.leftoversSummary(
      app.leftovers.length,
      formatBytes(app.leftoversSizeBytes, lang),
    );
  }

  function updateSummaryStripInPlace(): void {
    if (!shell) {
      return;
    }
    const visibleApps = getFilteredAndSortedApps();
    if (visibleApps.length === 0) {
      shell.summaryStrip.hidden = true;
      return;
    }
    const lang = deps.getLanguage();
    const uCopy = getCopy(lang).uninstaller;
    const visibleTotalBytes = visibleApps.reduce((sum, a) => sum + a.totalSizeBytes, 0);
    const anyPending = visibleApps.some((a) => a.sizesPending);
    const sizeText =
      anyPending && visibleTotalBytes === 0
        ? uCopy.calculatingSize
        : formatBytes(visibleTotalBytes, lang);

    const existingSpan = shell.summaryStrip.firstElementChild;
    const nextText = uCopy.summaryLine(visibleApps.length, sizeText);
    if (existingSpan) {
      existingSpan.textContent = nextText;
    } else {
      shell.summaryStrip.replaceChildren(el("span", "muted tabular", nextText));
    }
    shell.summaryStrip.hidden = false;
  }

  function patchRowSizesInPlace(
    app: InstalledAppEntry,
    refs: RenderedAppRowRefs,
    lang: AppLanguage,
    disabled: boolean,
  ): void {
    const uCopy = getCopy(lang).uninstaller;

    if (!app.sizesPending) {
      refs.sizeSlot.replaceChildren(
        document.createTextNode(formatBytes(app.totalSizeBytes, lang)),
      );
      if (refs.appBundleSizeEl) {
        refs.appBundleSizeEl.replaceChildren(
          document.createTextNode(formatBytes(app.appSizeBytes, lang)),
        );
      }
      for (const leftover of app.leftovers) {
        const lSizeEl = refs.leftoverSizeEls.get(leftover.id);
        if (lSizeEl) {
          lSizeEl.replaceChildren(
            document.createTextNode(formatBytes(leftover.sizeBytes, lang)),
          );
        }
      }
    }

    refs.leftoverMetaEl.textContent = formatLeftoverMeta(app, lang);

    if (refs.trashBtnLabel) {
      const totalSelected = computeSelectedTotalBytes(app);
      refs.trashBtnLabel.data = app.sizesPending
        ? uCopy.moveToTrashWithSize(uCopy.calculatingSize)
        : uCopy.moveToTrashWithSize(formatBytes(totalSelected, lang));
    }
    if (refs.trashBtn) {
      refs.trashBtn.disabled = disabled || app.sizesPending;
    }
  }

  function recomputeRenderedDustBars(appById: Map<string, InstalledAppEntry>): void {
    let maxBytes = 1;
    for (const appId of renderedRowRefs.keys()) {
      const app = appById.get(appId);
      if (app && app.totalSizeBytes > maxBytes) {
        maxBytes = app.totalSizeBytes;
      }
    }
    for (const [appId, refs] of renderedRowRefs.entries()) {
      const app = appById.get(appId);
      if (!app || !refs.dustFill) {
        continue;
      }
      const bytes = app.sizesPending ? 0 : app.totalSizeBytes;
      const pct = bytes > 0 ? Math.max(2, Math.min(100, (bytes / maxBytes) * 100)) : 0;
      refs.dustFill.style.setProperty("--bar-pct", `${pct.toFixed(1)}%`);
    }
  }

  function patchAllRenderedRowsInPlace(): void {
    if (!deps.isVisible() || !shell) {
      return;
    }
    const appById = new Map(panelState.apps.map((a) => [a.id, a]));
    const lang = deps.getLanguage();
    const disabled = isActionDisabled();

    for (const [appId, refs] of renderedRowRefs.entries()) {
      const app = appById.get(appId);
      if (!app) {
        continue;
      }
      patchRowSizesInPlace(app, refs, lang, disabled);
    }

    recomputeRenderedDustBars(appById);
    updateSummaryStripInPlace();
  }

  function applySizeUpdatesInPlace(updates: AppSizeUpdate[]): void {
    if (updates.length === 0) {
      return;
    }
    const appById = new Map(panelState.apps.map((a) => [a.id, a]));
    const updatedIds: string[] = [];

    for (const update of updates) {
      const app = appById.get(update.id);
      if (!app) {
        continue;
      }
      app.appSizeBytes = update.appSizeBytes;
      app.leftoversSizeBytes = update.leftoversSizeBytes;
      app.totalSizeBytes = update.totalSizeBytes;
      app.sizesPending = false;

      const sizeByLeftoverId = new Map(
        update.leftoverSizes.map((entry) => [entry.id, entry.sizeBytes]),
      );
      for (const leftover of app.leftovers) {
        const nextSize = sizeByLeftoverId.get(leftover.id);
        if (nextSize !== undefined) {
          leftover.sizeBytes = nextSize;
        }
      }
      app.leftovers.sort(
        (a, b) =>
          b.sizeBytes - a.sizeBytes || a.name.localeCompare(b.name) || a.path.localeCompare(b.path),
      );
      updatedIds.push(app.id);
    }

    if (!deps.isVisible() || !shell) {
      return;
    }

    const lang = deps.getLanguage();
    const disabled = isActionDisabled();

    for (const appId of updatedIds) {
      const app = appById.get(appId);
      const refs = renderedRowRefs.get(appId);
      if (!app || !refs) {
        continue;
      }
      patchRowSizesInPlace(app, refs, lang, disabled);
    }

    recomputeRenderedDustBars(appById);
    updateSummaryStripInPlace();
  }

  async function loadApps(force = false): Promise<void> {
    if (panelState.loading || panelState.streaming || panelState.mutating || (!force && panelState.loaded)) {
      return;
    }
    if (force) {
      clearPendingConfirmSafe();
      panelState.rowErrors.clear();
    }

    streamGen += 1;
    const activeGen = streamGen;
    panelState.loading = true;
    panelState.streaming = true;
    panelState.error = null;
    notify();

    const channel = new Channel<UninstallerEvent>();
    channel.onmessage = (msg) => {
      if (activeGen !== streamGen) {
        return;
      }
      if (msg.event === "appsDiscovered") {
        panelState.apps = msg.data.apps;
        panelState.loaded = true;
        panelState.loading = false;
        initLeftoverSelections(msg.data.apps);
        notify();
      } else if (msg.event === "sizesUpdated") {
        applySizeUpdatesInPlace(msg.data.updates);
      } else if (msg.event === "finished") {
        for (const app of panelState.apps) {
          app.sizesPending = false;
        }
        panelState.streaming = false;
        panelState.loading = false;
        deps.onStateChange();
        if (deps.isVisible()) {
          if (panelState.sortBy === "largest" && panelState.expandedAppIds.size === 0) {
            renderList();
          } else {
            patchAllRenderedRowsInPlace();
          }
        }
      }
    };

    try {
      const finalApps = await invoke<InstalledAppEntry[]>("stream_installed_apps", {
        onEvent: channel,
      });
      if (activeGen !== streamGen) {
        return;
      }
      if (!panelState.loaded) {
        panelState.apps = finalApps;
        panelState.loaded = true;
        initLeftoverSelections(finalApps);
      }
    } catch (err) {
      if (activeGen !== streamGen) {
        return;
      }
      panelState.error = String(err);
      for (const app of panelState.apps) {
        app.sizesPending = false;
      }
      if (force || panelState.loaded) {
        deps.showToast(getCopy(deps.getLanguage()).uninstaller.loadError(String(err)));
      }
    } finally {
      if (activeGen === streamGen) {
        for (const app of panelState.apps) {
          app.sizesPending = false;
        }
        panelState.loading = false;
        panelState.streaming = false;
        deps.onStateChange();
        if (deps.isVisible()) {
          if (!panelState.loaded || panelState.error) {
            render();
          } else {
            patchAllRenderedRowsInPlace();
          }
        }
      }
    }
  }

  function reconcileAppsAfterUninstall(
    targetApp: InstalledAppEntry,
    result: UninstallResult,
  ): void {
    if (result.appTrashed) {
      panelState.apps = panelState.apps.filter((a) => a.id !== targetApp.id);
      panelState.expandedAppIds.delete(targetApp.id);
      panelState.selectedLeftovers.delete(targetApp.id);
      panelState.rowErrors.delete(targetApp.id);
      return;
    }

    if (result.trashedPaths.length === 0) {
      return;
    }

    const removed = new Set(result.trashedPaths.map(normalizeMacPath));
    panelState.apps = panelState.apps.map((app) => {
      if (app.id !== targetApp.id) {
        return app;
      }
      const remainingLeftovers = app.leftovers.filter(
        (l) => !removed.has(normalizeMacPath(l.path)),
      );
      const selectedSet = panelState.selectedLeftovers.get(app.id);
      if (selectedSet) {
        const remainingIds = new Set(remainingLeftovers.map((l) => l.id));
        for (const id of selectedSet) {
          if (!remainingIds.has(id)) {
            selectedSet.delete(id);
          }
        }
      }
      const leftoversSizeBytes = remainingLeftovers.reduce((sum, l) => sum + l.sizeBytes, 0);
      return {
        ...app,
        leftovers: remainingLeftovers,
        leftoversSizeBytes,
        totalSizeBytes: app.appSizeBytes + leftoversSizeBytes,
      };
    });
  }

  async function executeUninstall(
    app: InstalledAppEntry,
    selectedLeftovers: AppLeftover[],
  ): Promise<void> {
    if (panelState.mutating) {
      return;
    }
    panelState.mutating = true;
    panelState.rowErrors.delete(app.id);
    notify();

    try {
      const sizeByPath = new Map<string, number>();
      sizeByPath.set(normalizeMacPath(app.appPath), app.appSizeBytes);
      for (const leftover of selectedLeftovers) {
        sizeByPath.set(normalizeMacPath(leftover.path), leftover.sizeBytes);
      }

      const leftoverPaths = selectedLeftovers.map((l) => l.path);
      const result = await invoke<UninstallResult>("uninstall_app", {
        appPath: app.appPath,
        leftoverPaths,
      });

      deps.clearConfirm(true);

      const lang = deps.getLanguage();
      const copy = getCopy(lang).uninstaller;

      reconcileAppsAfterUninstall(app, result);

      if (!result.appTrashed) {
        const reason = result.failed[0]?.reason ?? copy.uninstallUnknownFailure;
        panelState.rowErrors.set(app.id, reason);
        panelState.expandedAppIds.add(app.id);
        if (result.trashedPaths.length > 0) {
          deps.showToast(
            copy.uninstallAppFailedWithLeftovers(app.name, reason, result.trashedPaths.length),
          );
        } else {
          deps.showToast(copy.uninstallAppFailed(app.name, reason));
        }
      } else if (result.failed.length > 0) {
        deps.showToast(
          copy.uninstallPartial(app.name, result.trashedPaths.length, result.failed.length),
        );
      } else {
        deps.showToast(copy.uninstallSuccess(app.name, formatBytes(result.freedBytes, lang)));
      }

      if (result.trashedPaths.length > 0 || result.appTrashed) {
        const cleanedItems: CleanedPathItem[] = result.trashedPaths.map((p) => ({
          path: p,
          freedBytes: sizeByPath.get(normalizeMacPath(p)) ?? 0,
        }));
        await deps.onUninstalled(result.trashedPaths, cleanedItems);
      }
    } catch (err) {
      deps.clearConfirm(true);
      const errMsg = String(err);
      panelState.rowErrors.set(app.id, errMsg);
      panelState.expandedAppIds.add(app.id);
      deps.showToast(getCopy(deps.getLanguage()).uninstaller.uninstallError(errMsg));
    } finally {
      panelState.mutating = false;
      deps.clearConfirm(true);
      notify();
    }
  }

  function ensureShell(): UninstallerShell {
    if (shell) {
      return shell;
    }

    const controls = el("div", "uninstaller-controls");
    const searchBar = createSearchSortBar<AppSort>({
      searchInputId: "uninstaller-search-input",
      sortSelectId: "uninstaller-sort-select",
      debounceMs: 120,
      onSearchChange: (query) => {
        panelState.searchQuery = query;
        clearPendingConfirmSafe();
        renderList();
      },
      onSortChange: (value) => {
        panelState.sortBy = value;
        clearPendingConfirmSafe();
        renderList();
      },
    });

    const summaryStrip = el("div", "dev-summary-strip");
    summaryStrip.hidden = true;

    controls.append(searchBar.row, summaryStrip);

    const listHost = el("div", "uninstaller-list-host");

    shell = {
      controls,
      searchBar,
      summaryStrip,
      listHost,
    };
    return shell;
  }

  function syncControls(): void {
    const activeShell = ensureShell();
    const copy = getCopy(deps.getLanguage()).uninstaller;

    activeShell.searchBar.sync({
      query: panelState.searchQuery,
      placeholder: copy.searchPlaceholder,
      searchAria: copy.searchAria,
      clearAria: copy.clearSearchAria,
      sortValue: panelState.sortBy,
      sortAria: copy.sortAria,
      sortOptions: [
        { value: "largest", label: copy.sortLargest },
        { value: "name", label: copy.sortName },
      ],
    });
  }

  function getFilteredAndSortedApps(): InstalledAppEntry[] {
    const query = panelState.searchQuery.trim().toLowerCase();
    const filtered = panelState.apps.filter((app) => {
      if (query.length === 0) {
        return true;
      }
      const matchesName = app.name.toLowerCase().includes(query);
      const matchesBundle = app.bundleId ? app.bundleId.toLowerCase().includes(query) : false;
      const matchesPath = app.appPath.toLowerCase().includes(query);
      return matchesName || matchesBundle || matchesPath;
    });

    filtered.sort((a, b) => {
      if (panelState.sortBy === "name") {
        return (
          a.name.localeCompare(b.name, undefined, { sensitivity: "base" }) ||
          b.totalSizeBytes - a.totalSizeBytes
        );
      }
      return (
        b.totalSizeBytes - a.totalSizeBytes ||
        a.name.localeCompare(b.name, undefined, { sensitivity: "base" })
      );
    });

    return filtered;
  }

  function renderList(): void {
    if (!shell) {
      return;
    }
    const lang = deps.getLanguage();
    const copy = getCopy(lang);
    const uCopy = copy.uninstaller;
    const disabled = isActionDisabled();

    const activeEl = document.activeElement;
    const focusedId =
      activeEl instanceof HTMLElement && shell.listHost.contains(activeEl)
        ? (activeEl.dataset.focusId ?? null)
        : null;

    const currentList = shell.listHost.querySelector<HTMLElement>(".uninstaller-list");
    if (currentList) {
      savedScrollTop = currentList.scrollTop;
    }

    renderedRowRefs = new Map<string, RenderedAppRowRefs>();
    shell.listHost.replaceChildren();

    if (panelState.loading && !panelState.loaded) {
      shell.summaryStrip.hidden = true;
      const skeleton = createSkeletonList(5, true);
      skeleton.setAttribute("aria-label", uCopy.loading);
      shell.listHost.append(skeleton);
      return;
    }

    if (panelState.error && !panelState.loaded) {
      shell.summaryStrip.hidden = true;
      const retryBtn = el("button", "btn btn-secondary btn-xs", uCopy.retry);
      retryBtn.type = "button";
      retryBtn.disabled = panelState.loading;
      retryBtn.addEventListener("click", () => {
        void loadApps(true);
      });
      shell.listHost.append(
        createEmptyState(
          PackageX,
          uCopy.title,
          uCopy.loadError(panelState.error),
          retryBtn,
          "warn",
        ),
      );
      return;
    }

    if (panelState.apps.length === 0) {
      shell.summaryStrip.hidden = true;
      shell.listHost.append(
        createEmptyState(CheckCircle2, uCopy.emptyTitle, uCopy.emptyDesc, undefined, "ok"),
      );
      return;
    }

    const visibleApps = getFilteredAndSortedApps();
    updateSummaryStripInPlace();

    if (visibleApps.length === 0) {
      let resetBtn: HTMLButtonElement | undefined;
      if (panelState.searchQuery.trim().length > 0) {
        resetBtn = el("button", "btn btn-secondary btn-xs", uCopy.resetSearch);
        resetBtn.type = "button";
        resetBtn.addEventListener("click", () => {
          shell?.searchBar.clearSearch(false);
        });
      }
      shell.listHost.append(
        createEmptyState(Search, uCopy.searchEmptyTitle, uCopy.searchEmptyDesc, resetBtn),
      );
      return;
    }

    const maxAppBytes = Math.max(1, ...visibleApps.map((a) => a.totalSizeBytes));
    const list = el("div", "uninstaller-list");

    for (const app of visibleApps) {
      const isExpanded = panelState.expandedAppIds.has(app.id);
      const row = el("article", "item-row uninstaller-row");
      if (isExpanded) {
        row.classList.add("is-expanded");
      }

      const headerBtn = el("button", "uninstaller-row-btn");
      headerBtn.type = "button";
      headerBtn.dataset.focusId = `app:${app.id}`;
      headerBtn.setAttribute("aria-expanded", String(isExpanded));
      headerBtn.setAttribute("aria-label", uCopy.expandAppAria(app.name, isExpanded));
      headerBtn.addEventListener("click", () => {
        if (panelState.expandedAppIds.has(app.id)) {
          panelState.expandedAppIds.delete(app.id);
        } else {
          panelState.expandedAppIds.add(app.id);
        }
        renderList();
      });

      const rowHeader = el("div", "uninstaller-row-header");
      const iconSlot = createAppIconSlot(app);
      const rowContent = el("div", "uninstaller-row-content");

      const top = el("div", "item-top");
      const titleGroup = el("div", "item-title-group");
      const nameEl = el("span", "item-name", app.name);
      nameEl.title = app.appPath;
      titleGroup.append(nameEl);

      if (app.version) {
        const verText = formatVersionPill(app.version);
        if (verText) {
          titleGroup.append(el("span", "uninstaller-version-pill tabular", verText));
        }
      }

      if (app.isRunning) {
        const runPill = el("span", "uninstaller-running-pill", uCopy.runningBadge);
        runPill.title = uCopy.runningTooltip;
        titleGroup.append(runPill);
      }

      const rightTop = el("div", "uninstaller-right");
      const sizeSlot = el("span", "item-size");
      if (app.sizesPending) {
        sizeSlot.append(createSizePendingPill(uCopy.calculatingSize));
      } else {
        sizeSlot.textContent = formatBytes(app.totalSizeBytes, lang);
      }
      rightTop.append(sizeSlot);

      const chev = el("span", "uninstaller-chevron");
      chev.append(icon(isExpanded ? ChevronDown : ChevronRight, 12));
      rightTop.append(chev);

      top.append(titleGroup, rightTop);

      const dustBar = createDustBar(
        app.sizesPending ? 0 : app.totalSizeBytes,
        maxAppBytes,
        "accent",
      );
      const dustFill = dustBar.querySelector<HTMLElement>(".dust-bar-fill");

      const metaRow = el("div", "uninstaller-meta-row");
      const bundleLabel = app.bundleId ?? shortenHomePath(app.appPath);
      const bundleEl = el("span", "uninstaller-bundle-id", bundleLabel);
      bundleEl.title = app.bundleId ?? app.appPath;

      const leftoverMetaEl = el(
        "span",
        "uninstaller-leftover-meta tabular",
        formatLeftoverMeta(app, lang),
      );
      metaRow.append(bundleEl, leftoverMetaEl);

      rowContent.append(top, dustBar, metaRow);
      rowHeader.append(iconSlot, rowContent);
      headerBtn.append(rowHeader);
      row.append(headerBtn);

      let appBundleSizeEl: HTMLElement | null = null;
      const leftoverSizeEls = new Map<string, HTMLElement>();
      let trashBtn: HTMLButtonElement | null = null;
      let trashBtnLabel: Text | null = null;

      if (isExpanded) {
        const selectedSet = getSelectedSet(app);
        const details = el("div", "uninstaller-details");

        // .app bundle row (locked checked)
        const appRow = el("div", "uninstaller-entry-row is-app-bundle");
        const appLabelWrap = el("div", "uninstaller-entry-label");
        const lockedCb = el("input", "uninstaller-checkbox");
        lockedCb.type = "checkbox";
        lockedCb.checked = true;
        lockedCb.disabled = true;
        lockedCb.setAttribute("aria-label", uCopy.appBundleLockedAria);

        const appKindBadge = el("span", "uninstaller-kind-badge is-app", uCopy.appBundleBadge);
        const appBundleName = el("span", "uninstaller-entry-name", basenameOf(app.appPath));
        appBundleName.title = app.appPath;
        appLabelWrap.append(lockedCb, appKindBadge, appBundleName);

        const appRight = el("div", "uninstaller-entry-right");
        appBundleSizeEl = el("span", "uninstaller-entry-size tabular");
        if (app.sizesPending) {
          appBundleSizeEl.append(createSizePendingPill(uCopy.calculatingSize));
        } else {
          appBundleSizeEl.textContent = formatBytes(app.appSizeBytes, lang);
        }
        appRight.append(appBundleSizeEl);

        const revealAppBtn = el("button", "btn btn-ghost btn-icon-xs");
        revealAppBtn.type = "button";
        revealAppBtn.disabled = disabled;
        revealAppBtn.setAttribute("aria-label", copy.items.revealInFinder);
        revealAppBtn.title = copy.items.revealInFinder;
        revealAppBtn.append(icon(FolderOpen, 11));
        revealAppBtn.addEventListener("click", () => {
          void deps.revealInFinder(app.appPath);
        });
        appRight.append(revealAppBtn);
        appRow.append(appLabelWrap, appRight);
        details.append(appRow);

        // Prepare footer label node first so checkbox handlers can update it in place.
        const selectedTotalBytes = computeSelectedTotalBytes(app);
        trashBtnLabel = document.createTextNode(
          app.sizesPending
            ? uCopy.moveToTrashWithSize(uCopy.calculatingSize)
            : uCopy.moveToTrashWithSize(formatBytes(selectedTotalBytes, lang)),
        );

        // Leftover rows
        if (app.leftovers.length === 0) {
          details.append(el("p", "muted uninstaller-empty-leftovers", uCopy.noLeftoversFound));
        } else {
          for (const leftover of app.leftovers) {
            const lRow = el("div", "uninstaller-entry-row");
            const lLabelWrap = el("label", "uninstaller-entry-label");

            const cb = el("input", "uninstaller-checkbox");
            cb.type = "checkbox";
            cb.dataset.focusId = `leftover:${app.id}:${leftover.id}`;
            cb.checked = selectedSet.has(leftover.id);
            cb.disabled = disabled;
            cb.setAttribute("aria-label", uCopy.leftoverToggleAria(leftover.name));
            cb.addEventListener("change", () => {
              if (cb.checked) {
                selectedSet.add(leftover.id);
              } else {
                selectedSet.delete(leftover.id);
              }
              clearPendingConfirmSafe();
              if (trashBtnLabel) {
                const activeLang = deps.getLanguage();
                const activeCopy = getCopy(activeLang).uninstaller;
                const nextTotal = computeSelectedTotalBytes(app);
                trashBtnLabel.data = app.sizesPending
                  ? activeCopy.moveToTrashWithSize(activeCopy.calculatingSize)
                  : activeCopy.moveToTrashWithSize(formatBytes(nextTotal, activeLang));
              }
            });

            const kindLabel = uCopy.kindLabels[leftover.kind] ?? leftover.kind;
            const kindBadge = el("span", "uninstaller-kind-badge", kindLabel);
            const lName = el("span", "uninstaller-entry-name", leftover.name);
            lName.title = leftover.path;
            lLabelWrap.append(cb, kindBadge, lName);

            const lRight = el("div", "uninstaller-entry-right");
            const lSizeEl = el("span", "uninstaller-entry-size tabular");
            if (app.sizesPending) {
              lSizeEl.append(createSizePendingPill(uCopy.calculatingSize));
            } else {
              lSizeEl.textContent = formatBytes(leftover.sizeBytes, lang);
            }
            leftoverSizeEls.set(leftover.id, lSizeEl);
            lRight.append(lSizeEl);

            const revealLeftoverBtn = el("button", "btn btn-ghost btn-icon-xs");
            revealLeftoverBtn.type = "button";
            revealLeftoverBtn.disabled = disabled;
            revealLeftoverBtn.setAttribute("aria-label", copy.items.revealInFinder);
            revealLeftoverBtn.title = copy.items.revealInFinder;
            revealLeftoverBtn.append(icon(FolderOpen, 11));
            revealLeftoverBtn.addEventListener("click", () => {
              void deps.revealInFinder(leftover.path);
            });
            lRight.append(revealLeftoverBtn);

            lRow.append(lLabelWrap, lRight);
            details.append(lRow);
          }
        }

        const rowError = panelState.rowErrors.get(app.id);
        if (rowError) {
          const errBox = el("div", "uninstaller-row-error");
          errBox.setAttribute("role", "alert");
          errBox.append(el("p", "inline-error uninstaller-row-error-text", rowError));
          const dismissBtn = el("button", "btn btn-ghost btn-icon-xs uninstaller-error-dismiss");
          dismissBtn.type = "button";
          dismissBtn.setAttribute("aria-label", uCopy.dismissErrorAria);
          dismissBtn.title = uCopy.dismissErrorAria;
          dismissBtn.append(icon(X, 11));
          dismissBtn.addEventListener("click", () => {
            panelState.rowErrors.delete(app.id);
            renderList();
          });
          errBox.append(dismissBtn);
          details.append(errBox);
        }

        const footer = el("div", "uninstaller-card-footer");
        trashBtn = el("button", "btn btn-danger btn-xs tabular");
        trashBtn.type = "button";
        trashBtn.dataset.focusId = `trash:${app.id}`;
        trashBtn.disabled = disabled || app.sizesPending;
        trashBtn.append(icon(Trash2, 11), trashBtnLabel);
        trashBtn.addEventListener("click", () => {
          if (app.sizesPending) {
            return;
          }
          const snapshotLeftovers = app.leftovers.filter((l) => selectedSet.has(l.id));
          const snapshotBytes =
            app.appSizeBytes + snapshotLeftovers.reduce((sum, l) => sum + l.sizeBytes, 0);
          deps.requestConfirm({
            isPermanent: false,
            getLabel: () =>
              getCopy(deps.getLanguage()).uninstaller.confirmUninstall(
                app.name,
                snapshotLeftovers.length,
                formatBytes(snapshotBytes, deps.getLanguage()),
                app.isRunning,
              ),
            getActionLabel: (inProgress) => {
              const c = getCopy(deps.getLanguage());
              return inProgress ? c.items.moving : c.items.moveToTrash;
            },
            onConfirm: () => executeUninstall(app, snapshotLeftovers),
          });
        });
        footer.append(trashBtn);
        details.append(footer);

        row.append(details);
      }

      renderedRowRefs.set(app.id, {
        appId: app.id,
        sizeSlot,
        dustFill,
        leftoverMetaEl,
        appBundleSizeEl,
        leftoverSizeEls,
        trashBtn,
        trashBtnLabel,
      });

      list.append(row);
    }

    shell.listHost.append(list);
    list.scrollTop = savedScrollTop;
    if (focusedId) {
      const target = shell.listHost.querySelector<HTMLElement>(
        `[data-focus-id="${CSS.escape(focusedId)}"]`,
      );
      target?.focus({ preventScroll: true });
    }
  }

  function render(): void {
    const activeShell = ensureShell();
    if (activeShell.controls.parentElement !== deps.container) {
      deps.container.replaceChildren(activeShell.controls, activeShell.listHost);
    }
    syncControls();
    renderList();
  }

  function activate(): void {
    render();
    if (!panelState.loaded && !panelState.loading) {
      void loadApps(false);
    }
  }

  function deactivate(): void {
    const currentList = shell?.listHost.querySelector<HTMLElement>(".uninstaller-list");
    if (currentList) {
      savedScrollTop = currentList.scrollTop;
    }
    clearPendingConfirmSafe();
  }

  function refresh(): void {
    void loadApps(true);
  }

  function focusSearch(): void {
    shell?.searchBar.focusSearch();
  }

  function handleSearchEscape(): boolean {
    const activeEl = document.activeElement;
    if (
      shell &&
      activeEl instanceof HTMLInputElement &&
      activeEl === shell.searchBar.searchInput &&
      (panelState.searchQuery.length > 0 || activeEl.value.length > 0)
    ) {
      shell.searchBar.clearSearch(false);
      return true;
    }
    return false;
  }

  return {
    activate,
    deactivate,
    refresh,
    render,
    isBusy,
    isLoading,
    focusSearch,
    handleSearchEscape,
  };
}
