import {
  ChevronDown,
  ChevronRight,
  FolderOpen,
  Package,
  Terminal,
  Trash2,
  Wrench,
} from "lucide";
import { createSkeletonList, el, icon, shortenHomePath } from "../dom";
import { createDustBar } from "../dust-bar";
import { formatBytes, formatInt, getCopy } from "../i18n";
import type { DevTabContext } from "./dev-panel";

export function renderToolsTab(target: HTMLElement, ctx: DevTabContext): void {
  const { devState, deps } = ctx;
  const lang = deps.getLanguage();
  const copy = getCopy(lang);
  const tCopy = copy.dev.tools;
  const disabled = ctx.isActionDisabled();

  if (devState.loading.tools && !devState.toolsReport) {
    target.append(createSkeletonList(4));
    return;
  }

  if (devState.errors.tools && !devState.toolsReport) {
    const errPanel = el("section", "aqua-panel");
    errPanel.append(el("p", "inline-error", copy.dev.loadError(devState.errors.tools)));
    target.append(errPanel);
    return;
  }

  const report = devState.toolsReport;
  if (!report) {
    return;
  }

  const brew = report.homebrew;
  const brewCard = el("section", "aqua-panel");
  const brewHead = el("div", "surface-row");
  const brewTitle = el("div", "heading-with-icon");
  brewTitle.append(icon(Package, 13), el("h2", "section-heading", tCopy.brewTitle));
  if (brew.installed) {
    brewTitle.append(el("span", "ai-chip", tCopy.dryRunBadge));
  }
  brewHead.append(brewTitle);
  if (brew.installed && brew.reclaimableBytes > 0) {
    brewHead.append(el("span", "reclaim-safe", formatBytes(brew.reclaimableBytes, lang)));
  }
  brewCard.append(brewHead);

  if (!brew.installed) {
    brewCard.append(el("p", "muted", tCopy.brewNotInstalled));
  } else if (
    brew.outdatedCount === 0 &&
    brew.reclaimableBytes === 0 &&
    brew.autoremovePackages.length === 0
  ) {
    brewCard.append(el("p", "muted", tCopy.brewClean));
  } else {
    if (brew.outdatedCount > 0 || brew.reclaimableBytes > 0) {
      brewCard.append(
        el(
          "p",
          "muted tabular",
          tCopy.brewOutdatedSummary(
            formatInt(brew.outdatedCount, lang),
            formatBytes(brew.reclaimableBytes, lang),
          ),
        ),
      );

      const brewActions = el("div", "action-row");
      if (brew.previewLines.length > 0) {
        const togglePreviewBtn = el("button", "btn btn-ghost btn-xs");
        togglePreviewBtn.type = "button";
        togglePreviewBtn.setAttribute("aria-expanded", String(devState.brewPreviewExpanded));
        togglePreviewBtn.append(
          icon(devState.brewPreviewExpanded ? ChevronDown : ChevronRight, 11),
          document.createTextNode(
            devState.brewPreviewExpanded
              ? tCopy.hidePreview
              : tCopy.showPreview(brew.previewLines.length),
          ),
        );
        togglePreviewBtn.addEventListener("click", () => {
          devState.brewPreviewExpanded = !devState.brewPreviewExpanded;
          ctx.render();
        });
        brewActions.append(togglePreviewBtn);
      }

      const cleanupBtn = el("button", "btn btn-secondary btn-xs");
      cleanupBtn.type = "button";
      cleanupBtn.disabled = disabled;
      cleanupBtn.append(icon(Terminal, 11), document.createTextNode(tCopy.runCleanup));
      cleanupBtn.addEventListener("click", () => {
        deps.requestConfirm({
          isPermanent: true,
          getLabel: () =>
            getCopy(deps.getLanguage()).dev.tools.confirmBrewCleanup(
              formatBytes(brew.reclaimableBytes, deps.getLanguage()),
            ),
          getActionLabel: (inProgress) => {
            const c = getCopy(deps.getLanguage()).dev;
            return inProgress ? c.runningAction : c.runAction;
          },
          onConfirm: () => ctx.executeBrewClean("cleanup"),
        });
      });
      brewActions.append(cleanupBtn);
      brewCard.append(brewActions);

      if (devState.brewPreviewExpanded && brew.previewLines.length > 0) {
        brewCard.append(el("pre", "dev-preview-box", brew.previewLines.join("\n")));
      }
    }

    if (brew.autoremovePackages.length > 0) {
      const autoBlock = el("div", "dev-brew-autoremove");
      autoBlock.append(
        el("p", "muted", tCopy.autoremoveTitle(brew.autoremovePackages.length)),
      );
      const pkgChips = el("div", "ext-row");
      for (const pkg of brew.autoremovePackages.slice(0, 8)) {
        pkgChips.append(el("span", "ext-chip", pkg));
      }
      if (brew.autoremovePackages.length > 8) {
        pkgChips.append(el("span", "ext-chip", `+${brew.autoremovePackages.length - 8}`));
      }
      const autoBtn = el("button", "btn btn-secondary btn-xs");
      autoBtn.type = "button";
      autoBtn.disabled = disabled;
      autoBtn.append(icon(Terminal, 11), document.createTextNode(tCopy.runAutoremove));
      autoBtn.addEventListener("click", () => {
        deps.requestConfirm({
          isPermanent: true,
          getLabel: () =>
            getCopy(deps.getLanguage()).dev.tools.confirmBrewAutoremove(
              brew.autoremovePackages.length,
            ),
          getActionLabel: (inProgress) => {
            const c = getCopy(deps.getLanguage()).dev;
            return inProgress ? c.runningAction : c.runAction;
          },
          onConfirm: () => ctx.executeBrewClean("autoremove"),
        });
      });
      const autoFooter = el("div", "dev-card-footer");
      autoFooter.append(autoBtn);
      autoBlock.append(pkgChips, autoFooter);
      brewCard.append(autoBlock);
    }
  }
  target.append(brewCard);

  const cachesCard = el("section", "aqua-panel");
  const cachesHead = el("div", "surface-row");
  const cachesTitle = el("div", "heading-with-icon");
  cachesTitle.append(icon(Wrench, 13), el("h2", "section-heading", tCopy.cachesTitle));
  const cachesTotal = report.caches.reduce((sum, c) => sum + c.sizeBytes, 0);
  cachesHead.append(cachesTitle, el("span", "item-size", formatBytes(cachesTotal, lang)));
  cachesCard.append(cachesHead);

  if (report.caches.length === 0) {
    cachesCard.append(el("p", "muted", tCopy.cachesEmpty));
  } else {
    const maxCacheBytes = Math.max(1, ...report.caches.map((c) => c.sizeBytes));
    const list = el("div", "dev-sublist");
    for (const cache of report.caches) {
      const row = el("div", "subitem-row");
      const top = el("div", "subitem-top");
      const titleGroup = el("div", "item-title-group");
      titleGroup.append(
        el("span", "dev-eco-badge", cache.ecosystem),
        el("span", "subitem-name", cache.name),
      );
      top.append(titleGroup, el("span", "item-size", formatBytes(cache.sizeBytes, lang)));

      const bottom = el("div", "subitem-bottom");
      const pathHint = el("span", "subitem-reason dev-path-hint", shortenHomePath(cache.path));
      pathHint.title = cache.path;

      const actions = el("div", "subitem-actions");
      const revealBtn = el("button", "btn btn-ghost btn-icon-xs");
      revealBtn.type = "button";
      revealBtn.disabled = ctx.isBusy();
      revealBtn.setAttribute("aria-label", copy.items.revealInFinder);
      revealBtn.title = copy.items.revealInFinder;
      revealBtn.append(icon(FolderOpen, 11));
      revealBtn.addEventListener("click", () => {
        void deps.revealInFinder(cache.path);
      });

      const trashBtn = el("button", "btn btn-ghost btn-xs");
      trashBtn.type = "button";
      trashBtn.disabled = disabled;
      trashBtn.append(icon(Trash2, 11), document.createTextNode(copy.items.trash));
      trashBtn.addEventListener("click", () => {
        deps.requestConfirm({
          isPermanent: false,
          getLabel: () =>
            getCopy(deps.getLanguage()).dev.tools.confirmTrashCache(
              cache.name,
              formatBytes(cache.sizeBytes, deps.getLanguage()),
            ),
          getActionLabel: (inProgress) => {
            const c = getCopy(deps.getLanguage());
            return inProgress ? c.items.moving : c.items.moveToTrash;
          },
          onConfirm: () => ctx.executeTrashToolchainCache(cache.path, cache.name),
        });
      });

      actions.append(revealBtn, trashBtn);
      bottom.append(pathHint, actions);

      row.append(top, createDustBar(cache.sizeBytes, maxCacheBytes, "low"), bottom);
      list.append(row);
    }
    cachesCard.append(list);
  }

  target.append(cachesCard);
}
