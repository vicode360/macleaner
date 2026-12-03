import { ChevronLeft, RefreshCw, Search, X, createElement, type IconNode } from "lucide";

export function mustEl<T extends HTMLElement>(id: string): T {
  const node = id.startsWith("#")
    ? document.querySelector<T>(id)
    : (document.getElementById(id) as T | null);
  if (!node) {
    throw new Error(`Missing DOM element: ${id}`);
  }
  return node;
}

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) {
    node.className = className;
  }
  if (text !== undefined) {
    node.textContent = text;
  }
  return node;
}

export function icon(node: IconNode, size = 14, className?: string): SVGSVGElement {
  const attrs: Record<string, string | number> = {
    width: size,
    height: size,
    "stroke-width": 1.75,
    "aria-hidden": "true",
  };
  if (className) {
    attrs.class = className;
  }
  return createElement(node, attrs) as SVGSVGElement;
}

export type IconTileTone =
  | "blue"
  | "green"
  | "orange"
  | "red"
  | "purple"
  | "gray"
  | "teal"
  | "indigo"
  | "pink";

export function iconTile(node: IconNode, tone: IconTileTone, iconSize = 13): HTMLElement {
  const tile = el("span", `icon-tile is-${tone}`);
  tile.setAttribute("aria-hidden", "true");
  const svg = createElement(node, {
    width: iconSize,
    height: iconSize,
    "stroke-width": 2,
    "aria-hidden": "true",
  }) as SVGSVGElement;
  tile.append(svg);
  return tile;
}

export function normalizeMacPath(path: string): string {
  return path.replace(/\/+$/, "").toLowerCase();
}

export function shortenHomePath(path: string): string {
  return path.replace(/^\/Users\/[^/]+/, "~");
}

export function basenameOf(path: string): string {
  return path.split("/").filter(Boolean).pop() ?? path;
}

export function createSkeletonList(count: number, withAvatar = false): HTMLElement {
  const list = el("div", "skeleton-list");
  list.setAttribute("role", "status");
  list.setAttribute("aria-busy", "true");

  const rows = Math.max(1, count);
  for (let i = 0; i < rows; i += 1) {
    const row = el("div", "skeleton-row");
    row.setAttribute("aria-hidden", "true");
    if (withAvatar) {
      row.append(el("span", "skeleton-avatar"));
    }
    const lines = el("div", "skeleton-lines");
    lines.append(
      el("span", "skeleton-line is-title"),
      el("span", `skeleton-line ${i % 2 === 0 ? "is-medium" : "is-short"}`),
    );
    row.append(lines);
    list.append(row);
  }
  return list;
}

export type EmptyStateTone = "accent" | "ok" | "warn";

export function createEmptyState(
  iconNode: IconNode,
  title: string,
  desc: string,
  actionEl?: HTMLElement,
  tone: EmptyStateTone = "accent",
): HTMLElement {
  const wrap = el("div", "empty-state");
  const wellClass =
    tone === "ok"
      ? "empty-state-icon-well is-ok"
      : tone === "warn"
        ? "empty-state-icon-well is-warn"
        : "empty-state-icon-well";
  const well = el("span", wellClass);
  well.append(icon(iconNode, 18));
  wrap.append(
    well,
    el("h2", "empty-state-title", title),
    el("p", "empty-state-copy", desc),
  );
  if (actionEl) {
    wrap.append(actionEl);
  }
  return wrap;
}

export interface SearchSortOption<T extends string> {
  value: T;
  label: string;
}

export interface SearchSortBarOptions<T extends string> {
  searchInputId: string;
  sortSelectId: string;
  debounceMs?: number;
  onSearchChange: (query: string) => void;
  onSortChange: (value: T) => void;
}

export interface SearchSortBarSyncParams<T extends string> {
  query: string;
  placeholder: string;
  searchAria: string;
  clearAria: string;
  sortValue: T;
  sortAria: string;
  sortOptions: Array<SearchSortOption<T>>;
}

export interface SearchSortBar<T extends string> {
  row: HTMLElement;
  searchInput: HTMLInputElement;
  searchClearBtn: HTMLButtonElement;
  sortSelect: HTMLSelectElement;
  sync: (params: SearchSortBarSyncParams<T>) => void;
  clearSearch: (focusInput?: boolean) => void;
  focusSearch: () => void;
  cancelPendingSearch: () => void;
}

export function createSearchSortBar<T extends string>(
  options: SearchSortBarOptions<T>,
): SearchSortBar<T> {
  const debounceMs = options.debounceMs ?? 120;
  let debounceTimer: number | undefined;

  const row = el("div", "items-search-row");
  const searchWrap = el("div", "search-input-wrap");
  const searchIconWrap = el("span", "search-input-icon");
  searchIconWrap.append(icon(Search, 12));

  const searchInput = el("input", "search-input");
  searchInput.id = options.searchInputId;
  searchInput.type = "search";
  searchInput.autocomplete = "off";
  searchInput.spellcheck = false;

  const searchClearBtn = el("button", "search-clear-btn");
  searchClearBtn.type = "button";
  searchClearBtn.hidden = true;
  searchClearBtn.append(icon(X, 11));

  function cancelPendingSearch(): void {
    if (debounceTimer !== undefined) {
      window.clearTimeout(debounceTimer);
      debounceTimer = undefined;
    }
  }

  function clearSearch(focusInput = false): void {
    cancelPendingSearch();
    searchInput.value = "";
    searchClearBtn.hidden = true;
    options.onSearchChange("");
    if (focusInput) {
      searchInput.focus();
    }
  }

  searchInput.addEventListener("input", () => {
    const nextValue = searchInput.value;
    searchClearBtn.hidden = nextValue.length === 0;
    cancelPendingSearch();
    if (debounceMs <= 0) {
      options.onSearchChange(nextValue);
      return;
    }
    debounceTimer = window.setTimeout(() => {
      debounceTimer = undefined;
      options.onSearchChange(searchInput.value);
    }, debounceMs);
  });

  searchClearBtn.addEventListener("click", () => {
    clearSearch(true);
  });

  searchWrap.append(searchIconWrap, searchInput, searchClearBtn);

  const sortSelect = el("select", "select select-sort");
  sortSelect.id = options.sortSelectId;
  sortSelect.addEventListener("change", () => {
    options.onSortChange(sortSelect.value as T);
  });

  row.append(searchWrap, sortSelect);

  function sync(params: SearchSortBarSyncParams<T>): void {
    searchInput.placeholder = params.placeholder;
    searchInput.setAttribute("aria-label", params.searchAria);
    if (debounceTimer === undefined && searchInput.value !== params.query) {
      searchInput.value = params.query;
    }
    searchClearBtn.hidden = searchInput.value.length === 0;
    searchClearBtn.setAttribute("aria-label", params.clearAria);
    searchClearBtn.title = params.clearAria;

    sortSelect.setAttribute("aria-label", params.sortAria);
    if (sortSelect.options.length !== params.sortOptions.length) {
      sortSelect.replaceChildren();
      for (const opt of params.sortOptions) {
        const optEl = el("option", undefined, opt.label);
        optEl.value = opt.value;
        sortSelect.append(optEl);
      }
    } else {
      params.sortOptions.forEach((opt, idx) => {
        const optEl = sortSelect.options[idx];
        optEl.value = opt.value;
        optEl.textContent = opt.label;
      });
    }
    sortSelect.value = params.sortValue;
  }

  function focusSearch(): void {
    searchInput.focus();
    searchInput.select();
  }

  return {
    row,
    searchInput,
    searchClearBtn,
    sortSelect,
    sync,
    clearSearch,
    focusSearch,
    cancelPendingSearch,
  };
}

export interface SubViewHeaderOptions {
  backBtnId: string;
  titleIcon: IconNode;
  onBack: () => void;
  refresh?: {
    btnId: string;
    onRefresh: () => void;
  };
}

export interface SubViewHeaderUpdate {
  backText: string;
  backDisabled: boolean;
  titleText: string;
  refreshAria?: string;
  refreshDisabled?: boolean;
  refreshSpinning?: boolean;
}

export interface SubViewHeader {
  header: HTMLElement;
  backBtn: HTMLButtonElement;
  backLabel: HTMLElement;
  titleEl: HTMLElement;
  refreshBtn: HTMLButtonElement | null;
  update: (params: SubViewHeaderUpdate) => void;
}

export function createSubViewHeader(options: SubViewHeaderOptions): SubViewHeader {
  const header = el("div", "dev-subview-header");

  const backBtn = el("button", "btn btn-ghost btn-xs dev-back-btn");
  backBtn.id = options.backBtnId;
  backBtn.type = "button";
  const backLabel = el("span", "dev-back-label");
  backBtn.append(icon(ChevronLeft, 13), backLabel);
  backBtn.addEventListener("click", () => {
    options.onBack();
  });

  const titleWrap = el("div", "heading-with-icon");
  const titleEl = el("h2", "section-heading");
  titleWrap.append(icon(options.titleIcon, 13), titleEl);

  let refreshBtn: HTMLButtonElement | null = null;
  if (options.refresh) {
    const refreshCfg = options.refresh;
    refreshBtn = el("button", "btn btn-ghost btn-icon-xs");
    refreshBtn.id = refreshCfg.btnId;
    refreshBtn.type = "button";
    refreshBtn.append(icon(RefreshCw, 12));
    refreshBtn.addEventListener("click", () => {
      refreshCfg.onRefresh();
    });
    header.append(backBtn, titleWrap, refreshBtn);
  } else {
    header.append(backBtn, titleWrap);
  }

  function update(params: SubViewHeaderUpdate): void {
    backBtn.disabled = params.backDisabled;
    backLabel.textContent = params.backText;
    titleEl.textContent = params.titleText;
    if (refreshBtn) {
      if (params.refreshDisabled !== undefined) {
        refreshBtn.disabled = params.refreshDisabled;
      }
      if (params.refreshSpinning !== undefined) {
        refreshBtn.classList.toggle("is-spinning", params.refreshSpinning);
      }
      if (params.refreshAria !== undefined) {
        refreshBtn.setAttribute("aria-label", params.refreshAria);
        refreshBtn.title = params.refreshAria;
      }
    }
  }

  return {
    header,
    backBtn,
    backLabel,
    titleEl,
    refreshBtn,
    update,
  };
}
