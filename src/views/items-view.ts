import {
  ChevronDown,
  ChevronRight,
  EyeOff,
  FolderOpen,
  FolderSearch,
  ScanSearch,
  Search,
  Sparkles,
  Trash2,
  X,
} from "lucide";
import { updateConfirmBar } from "../confirm-bar";
import {
  createEmptyState,
  createSearchSortBar,
  el,
  icon,
  type SearchSortBar,
} from "../dom";
import { createDustBar, riskToDustVariant } from "../dust-bar";
import { formatBytes, formatDays, formatInt, getCopy } from "../i18n";
import {
  collectSafeTargets,
  isMutating,
  isScanningAny,
  state,
  type RiskFilter,
  type SortMode,
} from "../state";
import { getItemStorageCategory } from "../storage-bar";
import type { RiskLevel, ScanItem } from "../types";
import { createAiRefiningPill } from "./summary-view";

export interface ItemsViewDeps {
  panel: HTMLElement;
  onRunScan: () => Promise<void>;
  onRequestCleanSafe: (items?: ScanItem[]) => void;
  onRevealInFinder: (path: string) => Promise<void>;
  onIgnorePath: (path: string, displayName: string) => Promise<void>;
}

export interface ItemsViewController {
  render: () => void;
  focusSearch: () => void;
  handleSearchEscape: () => boolean;
  scheduleScrollHighlighted: () => void;
}

interface ItemsViewShell {
  controls: HTMLElement;
  searchBar: SearchSortBar<SortMode>;
  pillsWrap: HTMLElement;
  cleanSafeSlot: HTMLElement;
  subbar: HTMLElement;
  listHost: HTMLElement;
}

function riskSortOrder(risk: RiskLevel): number {
  if (risk === "baixo") {
    return 0;
  }
  if (risk === "medio") {
    return 1;
  }
  return 2;
}

export function createItemsView(deps: ItemsViewDeps): ItemsViewController {
  let shell: ItemsViewShell | null = null;
  let shouldScrollHighlightedIntoView = false;

  function hasActiveFilter(): boolean {
    return (
      state.riskFilter !== "todos" ||
      state.categoryFilter !== null ||
      state.searchQuery.trim().length > 0
    );
  }

  function getFilteredAndSortedItems(): ScanItem[] {
    if (!state.summary) {
      return [];
    }
    const query = state.searchQuery.trim().toLowerCase();

    const filtered = state.summary.items.filter((item) => {
      if (state.categoryFilter !== null && getItemStorageCategory(item) !== state.categoryFilter) {
        return false;
      }
      if (state.riskFilter === "orphan") {
        if (!item.isOrphanApp) {
          return false;
        }
      } else if (state.riskFilter !== "todos" && item.risk !== state.riskFilter) {
        return false;
      }
      if (query.length > 0) {
        const matchesName = item.name.toLowerCase().includes(query);
        const matchesPath = item.path.toLowerCase().includes(query);
        const matchesReason = item.reason.toLowerCase().includes(query);
        const matchesSub = item.subitems.some((sub) => sub.name.toLowerCase().includes(query));
        if (!matchesName && !matchesPath && !matchesReason && !matchesSub) {
          return false;
        }
      }
      return true;
    });

    filtered.sort((a, b) => {
      if (state.sortBy === "oldest") {
        return b.daysSinceModified - a.daysSinceModified || b.sizeBytes - a.sizeBytes;
      }
      if (state.sortBy === "safest") {
        return (
          riskSortOrder(a.risk) - riskSortOrder(b.risk) ||
          b.cleanableBytes - a.cleanableBytes ||
          b.sizeBytes - a.sizeBytes
        );
      }
      return b.sizeBytes - a.sizeBytes || a.name.localeCompare(b.name);
    });

    return filtered;
  }

  function ensureShell(): ItemsViewShell {
    if (shell) {
      return shell;
    }

    const controls = el("div", "items-controls");
    const searchBar = createSearchSortBar<SortMode>({
      searchInputId: "items-search-input",
      sortSelectId: "items-sort-select",
      debounceMs: 120,
      onSearchChange: (query) => {
        state.searchQuery = query;
        renderList();
      },
      onSortChange: (value) => {
        state.sortBy = value;
        renderList();
      },
    });

    const toolbar = el("div", "items-toolbar");
    const pillsWrap = el("div", "filter-pills");
    const cleanSafeSlot = el("div", "dev-inline-actions");
    toolbar.append(pillsWrap, cleanSafeSlot);

    const subbar = el("div", "items-subbar");
    subbar.hidden = true;

    controls.append(searchBar.row, toolbar, subbar);
    const listHost = el("div", "items-list-host");

    shell = {
      controls,
      searchBar,
      pillsWrap,
      cleanSafeSlot,
      subbar,
      listHost,
    };
    return shell;
  }

  function syncControls(): void {
    if (!state.summary) {
      return;
    }
    const activeShell = ensureShell();
    const copy = getCopy(state.language);

    activeShell.searchBar.sync({
      query: state.searchQuery,
      placeholder: copy.items.searchPlaceholder,
      searchAria: copy.items.searchAria,
      clearAria: copy.items.clearSearchAria,
      sortValue: state.sortBy,
      sortAria: copy.items.sortAria,
      sortOptions: [
        { value: "largest", label: copy.items.sortLargest },
        { value: "oldest", label: copy.items.sortOldest },
        { value: "safest", label: copy.items.sortSafest },
      ],
    });

    const hasOrphans = state.summary.items.some((item) => item.isOrphanApp);
    if (state.riskFilter === "orphan" && !hasOrphans) {
      state.riskFilter = "todos";
    }

    const filters: Array<{ id: RiskFilter; label: string; extraClass?: string }> = [
      { id: "todos", label: copy.items.filterAll },
      { id: "baixo", label: copy.risk.baixo },
      { id: "medio", label: copy.risk.medio },
      { id: "alto", label: copy.risk.alto },
    ];
    if (hasOrphans) {
      filters.push({ id: "orphan", label: copy.items.filterOrphan, extraClass: "is-orphan" });
    }

    const activePillEl = document.activeElement;
    const focusedFilterId =
      activePillEl instanceof HTMLElement && activeShell.pillsWrap.contains(activePillEl)
        ? (activePillEl.dataset.filterId ?? null)
        : null;

    activeShell.pillsWrap.replaceChildren();
    for (const filter of filters) {
      const pill = el(
        "button",
        `filter-pill${filter.extraClass ? ` ${filter.extraClass}` : ""}`,
        filter.label,
      );
      const active = state.riskFilter === filter.id;
      pill.type = "button";
      pill.dataset.filterId = filter.id;
      pill.classList.toggle("is-active", active);
      pill.setAttribute("aria-pressed", active ? "true" : "false");
      pill.addEventListener("click", () => {
        state.riskFilter = filter.id;
        syncControls();
        renderList();
      });
      activeShell.pillsWrap.append(pill);
    }

    if (focusedFilterId) {
      const target = activeShell.pillsWrap.querySelector<HTMLElement>(
        `[data-filter-id="${CSS.escape(focusedFilterId)}"]`,
      );
      target?.focus({ preventScroll: true });
    }

    activeShell.subbar.replaceChildren();
    if (state.categoryFilter !== null) {
      const cat = state.categoryFilter;
      const chip = el("span", "category-filter-chip");
      chip.append(
        el("span", `storage-dot is-${cat}`),
        el("span", undefined, copy.storage.categories[cat]),
      );
      const clearBtn = el("button", "category-filter-clear");
      clearBtn.type = "button";
      clearBtn.setAttribute("aria-label", copy.items.clearCategoryFilterAria);
      clearBtn.title = copy.items.clearCategoryFilterAria;
      clearBtn.append(icon(X, 11));
      clearBtn.addEventListener("click", () => {
        state.categoryFilter = null;
        syncControls();
        renderList();
      });
      chip.append(clearBtn);
      activeShell.subbar.append(chip);
    }
    if (state.aiRefiningCount > 0 && !state.scanning) {
      activeShell.subbar.append(createAiRefiningPill());
    }
    activeShell.subbar.hidden = activeShell.subbar.childElementCount === 0;
  }

  function updateCleanSafeButton(visibleItems: ScanItem[]): void {
    if (!shell || !state.summary) {
      return;
    }
    const copy = getCopy(state.language);
    shell.cleanSafeSlot.replaceChildren();
    const scopedItems = hasActiveFilter() ? visibleItems : state.summary.items;
    const safeTargets = collectSafeTargets(scopedItems);
    if (safeTargets.paths.length > 0) {
      const cleanAllBtn = el("button", "btn btn-secondary btn-xs");
      cleanAllBtn.type = "button";
      cleanAllBtn.disabled = isScanningAny() || isMutating();
      cleanAllBtn.append(icon(Trash2, 11), document.createTextNode(copy.items.cleanSafe));
      cleanAllBtn.addEventListener("click", () => {
        const currentScope = hasActiveFilter()
          ? getFilteredAndSortedItems()
          : state.summary?.items;
        deps.onRequestCleanSafe(currentScope);
      });
      shell.cleanSafeSlot.append(cleanAllBtn);
    }
  }

  function renderList(): void {
    if (!state.summary || !shell) {
      return;
    }
    const copy = getCopy(state.language);
    const activeEl = document.activeElement;
    const focusedId =
      activeEl instanceof HTMLElement && shell.listHost.contains(activeEl)
        ? (activeEl.dataset.focusId ?? null)
        : null;
    const prevScroll = shell.listHost.querySelector<HTMLElement>(".items-list")?.scrollTop ?? 0;
    shell.listHost.replaceChildren();

    const visibleItems = getFilteredAndSortedItems();
    updateCleanSafeButton(visibleItems);

    if (visibleItems.length === 0) {
      let resetBtn: HTMLButtonElement | undefined;
      if (hasActiveFilter()) {
        resetBtn = el("button", "btn btn-secondary btn-xs", copy.items.resetFilters);
        resetBtn.type = "button";
        resetBtn.addEventListener("click", () => {
          state.riskFilter = "todos";
          state.categoryFilter = null;
          state.searchQuery = "";
          shell?.searchBar.cancelPendingSearch();
          syncControls();
          renderList();
        });
      }
      shell.listHost.append(
        createEmptyState(Search, copy.items.filterEmptyTitle, copy.items.filterEmptyDesc, resetBtn),
      );
      return;
    }

    const maxItemBytes = Math.max(1, ...visibleItems.map((item) => item.sizeBytes));
    const list = el("div", "items-list");
    let highlightedEl: HTMLElement | null = null;

    for (const item of visibleItems) {
      const row = el("article", "item-row");
      if (state.highlightedItemId === item.id) {
        row.classList.add("is-highlighted");
        highlightedEl = row;
      }

      const top = el("div", "item-top");
      const titleGroup = el("div", "item-title-group");
      titleGroup.append(el("span", `risk-badge risk-${item.risk}`, copy.risk[item.risk]));

      const nameSpan = el("span", "item-name", item.name);
      nameSpan.title = item.path;
      titleGroup.append(nameSpan);

      // Keep rows uncluttered: max 2 inline badges (risk + optional orphan OR AI chip)
      if (item.isOrphanApp) {
        titleGroup.append(el("span", "orphan-badge", copy.items.orphanBadge));
      } else if (item.aiClassified) {
        const chip = el("span", "ai-chip");
        chip.append(icon(Sparkles, 10), document.createTextNode(copy.items.aiChip));
        titleGroup.append(chip);
      }

      top.append(
        titleGroup,
        el("span", "item-size", formatBytes(item.sizeBytes, state.language)),
      );

      const dustBar = createDustBar(item.sizeBytes, maxItemBytes, riskToDustVariant(item.risk));
      const reason = el("p", "item-reason", item.reason);
      row.append(top, dustBar, reason);

      if (item.topExtensions.length > 0) {
        const extRow = el("div", "ext-row");
        for (const ext of item.topExtensions.slice(0, 4)) {
          extRow.append(
            el("span", "ext-chip", `${ext.ext} · ${formatBytes(ext.sizeBytes, state.language)}`),
          );
        }
        row.append(extRow);
      }

      const footer = el("div", "item-footer");
      const cleanableNote =
        item.cleanableBytes > 0 && item.risk !== "baixo"
          ? copy.items.cleanableNote(formatBytes(item.cleanableBytes, state.language))
          : "";
      const meta = el(
        "span",
        "item-meta tabular",
        `${copy.items.filesCount(formatInt(item.fileCount, state.language))} · ${formatDays(item.daysSinceModified, state.language)}${cleanableNote}`,
      );
      meta.title = item.path;

      const actions = el("div", "item-actions");
      const isExpanded = state.expandedItemIds.has(item.id);
      if (item.subitems.length > 0) {
        const expandBtn = el("button", "btn btn-ghost btn-xs tabular");
        expandBtn.type = "button";
        expandBtn.dataset.focusId = `subfolders:${item.id}`;
        expandBtn.setAttribute("aria-expanded", String(isExpanded));
        expandBtn.append(
          icon(isExpanded ? ChevronDown : ChevronRight, 11),
          document.createTextNode(
            isExpanded ? copy.items.hide : copy.items.subfoldersCount(item.subitems.length),
          ),
        );
        expandBtn.addEventListener("click", () => {
          if (state.expandedItemIds.has(item.id)) {
            state.expandedItemIds.delete(item.id);
          } else {
            state.expandedItemIds.add(item.id);
          }
          renderList();
        });
        actions.append(expandBtn);
      }

      const secondaryActions = el("div", "item-secondary-actions");

      const revealBtn = el("button", "btn btn-ghost btn-icon-xs");
      revealBtn.type = "button";
      revealBtn.disabled = isMutating();
      revealBtn.setAttribute("aria-label", copy.items.revealInFinder);
      revealBtn.title = copy.items.revealInFinder;
      revealBtn.append(icon(FolderOpen, 12));
      revealBtn.addEventListener("click", () => {
        void deps.onRevealInFinder(item.path);
      });

      const ignoreBtn = el("button", "btn btn-ghost btn-icon-xs");
      ignoreBtn.type = "button";
      ignoreBtn.disabled = isScanningAny() || isMutating();
      ignoreBtn.setAttribute("aria-label", copy.items.ignoreAlways);
      ignoreBtn.title = copy.items.ignoreAlways;
      ignoreBtn.append(icon(EyeOff, 12));
      ignoreBtn.addEventListener("click", () => {
        void deps.onIgnorePath(item.path, item.name);
      });

      secondaryActions.append(revealBtn, ignoreBtn);
      actions.append(secondaryActions);

      const trashBtn = el("button", "btn btn-ghost btn-xs");
      trashBtn.type = "button";
      trashBtn.disabled = isScanningAny() || isMutating();
      trashBtn.append(icon(Trash2, 11), document.createTextNode(copy.items.trash));
      trashBtn.addEventListener("click", () => {
        state.pendingConfirm = {
          kind: "trash",
          originTab: "itens",
          isPermanent: false,
          paths: [item.path],
          getLabel: () =>
            getCopy(state.language).items.confirmTrashItem(
              item.name,
              formatBytes(item.sizeBytes, state.language),
            ),
        };
        updateConfirmBar();
      });
      actions.append(trashBtn);

      footer.append(meta, actions);
      row.append(footer);

      if (isExpanded && item.subitems.length > 0) {
        const subPanel = el("div", "subitems-panel");
        for (const sub of item.subitems) {
          const subRow = el("div", "subitem-row");
          const subTop = el("div", "subitem-top");
          const subTitle = el("div", "item-title-group");
          subTitle.append(
            el("span", `risk-badge risk-${sub.risk}`, copy.risk[sub.risk]),
            el("span", "subitem-name", sub.name),
          );
          subTitle.title = sub.path;
          subTop.append(
            subTitle,
            el("span", "item-size", formatBytes(sub.sizeBytes, state.language)),
          );

          const subDustBar = createDustBar(
            sub.sizeBytes,
            Math.max(1, item.sizeBytes),
            riskToDustVariant(sub.risk),
            true,
            item.sizeBytes,
          );

          const subBottom = el("div", "subitem-bottom");
          subBottom.append(
            el(
              "span",
              "subitem-reason",
              `${sub.reason} (${copy.items.filesCount(formatInt(sub.fileCount, state.language))} · ${formatDays(sub.daysSinceModified, state.language)})`,
            ),
          );

          const subActions = el("div", "subitem-actions");

          const subRevealBtn = el("button", "btn btn-ghost btn-icon-xs");
          subRevealBtn.type = "button";
          subRevealBtn.disabled = isMutating();
          subRevealBtn.setAttribute("aria-label", copy.items.revealInFinder);
          subRevealBtn.title = copy.items.revealInFinder;
          subRevealBtn.append(icon(FolderOpen, 11));
          subRevealBtn.addEventListener("click", () => {
            void deps.onRevealInFinder(sub.path);
          });
          subActions.append(subRevealBtn);

          const subTrashBtn = el("button", "btn btn-ghost btn-xs");
          subTrashBtn.type = "button";
          subTrashBtn.disabled = isScanningAny() || isMutating();
          subTrashBtn.append(icon(Trash2, 11), document.createTextNode(copy.items.trash));
          subTrashBtn.addEventListener("click", () => {
            state.pendingConfirm = {
              kind: "trash",
              originTab: "itens",
              isPermanent: false,
              paths: [sub.path],
              getLabel: () =>
                getCopy(state.language).items.confirmTrashItem(
                  sub.name,
                  formatBytes(sub.sizeBytes, state.language),
                ),
            };
            updateConfirmBar();
          });
          subActions.append(subTrashBtn);

          subBottom.append(subActions);
          subRow.append(subTop, subDustBar, subBottom);
          subPanel.append(subRow);
        }
        row.append(subPanel);
      }

      list.append(row);
    }

    shell.listHost.append(list);
    if (shouldScrollHighlightedIntoView) {
      shouldScrollHighlightedIntoView = false;
      if (highlightedEl) {
        highlightedEl.scrollIntoView({ block: "nearest" });
      } else {
        list.scrollTop = prevScroll;
      }
    } else {
      list.scrollTop = prevScroll;
    }
    if (focusedId) {
      const target = shell.listHost.querySelector<HTMLElement>(
        `[data-focus-id="${CSS.escape(focusedId)}"]`,
      );
      target?.focus({ preventScroll: true });
    }
  }

  function render(): void {
    const copy = getCopy(state.language);

    if (!state.summary) {
      deps.panel.replaceChildren();
      const btn = el("button", "btn btn-primary");
      btn.type = "button";
      btn.disabled = isScanningAny() || isMutating();
      btn.append(
        icon(ScanSearch, 14),
        document.createTextNode(state.scanning ? copy.summary.scanning : copy.summary.scanDisk),
      );
      btn.addEventListener("click", () => {
        void deps.onRunScan();
      });
      deps.panel.append(
        createEmptyState(FolderSearch, copy.items.emptyTitle, copy.items.emptyDesc, btn),
      );
      return;
    }

    const activeShell = ensureShell();
    if (activeShell.controls.parentElement !== deps.panel) {
      deps.panel.replaceChildren(activeShell.controls, activeShell.listHost);
    }
    syncControls();
    renderList();
  }

  function focusSearch(): void {
    if (!state.summary) {
      return;
    }
    shell?.searchBar.focusSearch();
  }

  function handleSearchEscape(): boolean {
    const activeEl = document.activeElement;
    if (
      shell &&
      activeEl instanceof HTMLInputElement &&
      activeEl === shell.searchBar.searchInput
    ) {
      if (state.searchQuery.length > 0 || activeEl.value.length > 0) {
        shell.searchBar.clearSearch(false);
      } else {
        activeEl.blur();
      }
      return true;
    }
    return false;
  }

  function scheduleScrollHighlighted(): void {
    shouldScrollHighlightedIntoView = true;
  }

  return {
    render,
    focusSearch,
    handleSearchEscape,
    scheduleScrollHighlighted,
  };
}
