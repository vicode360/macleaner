import { Layers, Link2, createElement, type IconNode } from "lucide";
import { formatBytes, formatInt, getCopy } from "./i18n";
import type { AppLanguage, ScanItem, ScanSummary, StorageCategoryKey } from "./types";

interface CategoryBucket {
  key: StorageCategoryKey;
  bytes: number;
  count: number;
}

export function getItemStorageCategory(item: ScanItem): StorageCategoryKey {
  if (item.isOrphanApp || item.category === "orphan") {
    return "orphan";
  }
  if (item.category === "developer") {
    return "developer";
  }
  if (item.category === "browser") {
    return "browser";
  }
  if (item.category === "ai") {
    return "ai";
  }
  if (item.category === "apps") {
    return "apps";
  }
  return "other";
}

function el<K extends keyof HTMLElementTagNameMap>(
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

function icon(iconNode: IconNode, size = 13): SVGElement {
  return createElement(iconNode, {
    width: size,
    height: size,
    "stroke-width": 1.75,
    "aria-hidden": "true",
  });
}

export function createStorageBreakdownCard(params: {
  summary: ScanSummary;
  language: AppLanguage;
  onSelectCategory: (category: StorageCategoryKey) => void;
}): HTMLElement | null {
  const { summary, language, onSelectCategory } = params;
  const copy = getCopy(language);
  const sCopy = copy.storage;

  const totals = new Map<StorageCategoryKey, { bytes: number; count: number }>();
  for (const item of summary.items) {
    const key = getItemStorageCategory(item);
    const prev = totals.get(key) ?? { bytes: 0, count: 0 };
    prev.bytes += Math.max(0, item.sizeBytes);
    prev.count += 1;
    totals.set(key, prev);
  }

  const buckets: CategoryBucket[] = Array.from(totals.entries())
    .map(([key, stats]) => ({ key, bytes: stats.bytes, count: stats.count }))
    .filter((b) => b.bytes > 0)
    .sort((a, b) => b.bytes - a.bytes);

  if (buckets.length === 0) {
    return null;
  }

  const totalBytes = Math.max(
    1,
    buckets.reduce((acc, b) => acc + b.bytes, 0),
  );

  const section = el("section", "aqua-panel storage-breakdown-panel");

  const head = el("div", "surface-row");
  const titleWrap = el("div", "heading-with-icon");
  titleWrap.append(icon(Layers, 14), el("h2", "section-heading", sCopy.title));
  head.append(titleWrap, el("span", "muted storage-hint", sCopy.clickToFilter));
  section.append(head);

  const barTrack = el("div", "storage-bar-track");
  barTrack.setAttribute("role", "group");
  barTrack.setAttribute("aria-label", sCopy.title);

  for (const bucket of buckets) {
    const pct = (bucket.bytes / totalBytes) * 100;
    const pctRounded = pct < 1 ? "<1%" : `${Math.round(pct)}%`;
    const label = sCopy.categories[bucket.key];
    const formatted = formatBytes(bucket.bytes, language);

    const seg = el("button", `storage-bar-seg is-${bucket.key}`);
    seg.type = "button";
    seg.style.flexGrow = String(bucket.bytes);
    seg.style.flexBasis = `${Math.max(2, pct).toFixed(2)}%`;
    seg.title = `${label} · ${formatted} (${pctRounded})`;
    seg.setAttribute("aria-label", `${label}: ${formatted} (${pctRounded})`);
    seg.addEventListener("click", () => {
      onSelectCategory(bucket.key);
    });
    barTrack.append(seg);
  }
  section.append(barTrack);

  const legend = el("div", "storage-legend");
  for (const bucket of buckets) {
    const label = sCopy.categories[bucket.key];
    const formatted = formatBytes(bucket.bytes, language);

    const chip = el("button", "storage-legend-chip");
    chip.type = "button";
    chip.title = `${label} · ${formatted}`;
    chip.append(
      el("span", `storage-dot is-${bucket.key}`),
      el("span", "storage-chip-label", label),
      el("span", "storage-chip-size tabular", formatted),
    );
    chip.addEventListener("click", () => {
      onSelectCategory(bucket.key);
    });
    legend.append(chip);
  }
  section.append(legend);

  if (summary.deduplicatedHardlinks > 0) {
    const footnote = el("div", "hardlink-footnote tabular");
    footnote.append(
      icon(Link2, 11),
      el(
        "span",
        undefined,
        sCopy.hardlinksDedup(
          formatInt(summary.deduplicatedHardlinks, language),
          formatBytes(summary.hardlinkSavedBytes, language),
        ),
      ),
    );
    section.append(footnote);
  }

  return section;
}
