import {
  AppWindow,
  ChevronRight,
  Code2,
  Folder,
  Globe,
  Link2,
  PackageX,
  Sparkles,
  type IconNode,
} from "lucide";
import { el, icon, iconTile, type IconTileTone } from "./dom";
import { formatBytes, formatInt, getCopy } from "./i18n";
import type { AppLanguage, ScanItem, ScanSummary, StorageCategoryKey } from "./types";

interface CategoryBucket {
  key: StorageCategoryKey;
  bytes: number;
  count: number;
}

const CATEGORY_VISUALS: Record<StorageCategoryKey, { icon: IconNode; tone: IconTileTone }> = {
  developer: { icon: Code2, tone: "blue" },
  orphan: { icon: PackageX, tone: "purple" },
  browser: { icon: Globe, tone: "teal" },
  ai: { icon: Sparkles, tone: "orange" },
  apps: { icon: AppWindow, tone: "green" },
  other: { icon: Folder, tone: "gray" },
};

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

  const section = el("section", "settings-section storage-breakdown-section");

  const head = el("div", "section-header-row");
  head.append(
    el("h2", "section-label", sCopy.title),
    el("span", "section-meta", sCopy.clickToFilter),
  );
  section.append(head);

  const group = el("div", "inset-group storage-breakdown-group");

  const barRow = el("div", "group-row storage-bar-row");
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
  barRow.append(barTrack);
  group.append(barRow);

  for (const bucket of buckets) {
    const label = sCopy.categories[bucket.key];
    const formatted = formatBytes(bucket.bytes, language);
    const visual = CATEGORY_VISUALS[bucket.key];

    const row = el("button", "group-row is-interactive has-tile storage-cat-row");
    row.type = "button";
    row.title = `${label} · ${formatted}`;

    const main = el("span", "group-row-main");
    main.append(el("span", "group-row-title", label));

    const trailing = el("span", "group-row-trailing");
    trailing.append(
      el("span", "group-row-value tabular", formatted),
      el("span", "row-chevron"),
    );
    trailing.lastElementChild?.append(icon(ChevronRight, 13));

    row.append(iconTile(visual.icon, visual.tone), main, trailing);
    row.addEventListener("click", () => {
      onSelectCategory(bucket.key);
    });
    group.append(row);
  }

  if (summary.deduplicatedHardlinks > 0) {
    const footnote = el("div", "group-row hardlink-footnote tabular");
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
    group.append(footnote);
  }

  section.append(group);
  return section;
}
