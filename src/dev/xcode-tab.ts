import { CheckCircle2, FolderOpen, Hammer, Trash2 } from "lucide";
import { createEmptyState, createSkeletonList, el, icon } from "../dom";
import { createDustBar } from "../dust-bar";
import { formatBytes, formatDays, formatInt, getCopy } from "../i18n";
import type { DevTabContext } from "./dev-panel";

export function renderXcodeTab(target: HTMLElement, ctx: DevTabContext): void {
  const { devState, deps } = ctx;
  const lang = deps.getLanguage();
  const copy = getCopy(lang);
  const xCopy = copy.dev.xcode;
  const disabled = ctx.isActionDisabled();

  if (devState.loading.xcode && !devState.xcodeReport) {
    target.append(createSkeletonList(4));
    return;
  }

  if (devState.errors.xcode && !devState.xcodeReport) {
    const errPanel = el("section", "aqua-panel");
    errPanel.append(el("p", "inline-error", copy.dev.loadError(devState.errors.xcode)));
    target.append(errPanel);
    return;
  }

  const report = devState.xcodeReport;
  if (
    !report ||
    (!report.installed &&
      report.areas.length === 0 &&
      report.unavailableSimulators.length === 0 &&
      report.runtimes.length === 0)
  ) {
    target.append(createEmptyState(Hammer, xCopy.notInstalledTitle, xCopy.notInstalledDesc));
    return;
  }

  const summaryCard = el("section", "aqua-panel dev-compact-panel");
  const summaryHead = el("div", "surface-row");
  const titleWrap = el("div", "heading-with-icon");
  titleWrap.append(icon(Hammer, 13), el("h2", "section-heading", xCopy.summaryTitle));
  summaryHead.append(
    titleWrap,
    el("span", "reclaim-safe", formatBytes(report.totalReclaimableBytes, lang)),
  );
  summaryCard.append(summaryHead);
  target.append(summaryCard);

  if (
    report.areas.length === 0 &&
    report.unavailableSimulators.length === 0 &&
    report.runtimes.length === 0
  ) {
    target.append(
      createEmptyState(CheckCircle2, xCopy.allCleanTitle, xCopy.allCleanDesc, undefined, "ok"),
    );
    return;
  }

  if (report.unavailableSimulators.length > 0) {
    const card = el("section", "aqua-panel");
    const head = el("div", "surface-row");
    const left = el("div", "heading-with-icon");
    left.append(
      el("h3", "section-heading", xCopy.unavailableTitle),
      el(
        "span",
        "snapshot-count-pill has-items tabular",
        formatInt(report.unavailableSimulators.length, lang),
      ),
    );
    head.append(left, el("span", "item-size", formatBytes(report.unavailableTotalBytes, lang)));
    card.append(head, el("p", "muted", xCopy.unavailableDesc));

    const preview = el("div", "ext-row");
    for (const sim of report.unavailableSimulators.slice(0, 3)) {
      preview.append(el("span", "ext-chip", sim.name));
    }
    if (report.unavailableSimulators.length > 3) {
      preview.append(
        el("span", "ext-chip", xCopy.moreCount(report.unavailableSimulators.length - 3)),
      );
    }
    card.append(preview);

    const actionRow = el("div", "dev-card-footer");
    const cleanBtn = el("button", "btn btn-secondary btn-xs");
    cleanBtn.type = "button";
    cleanBtn.disabled = disabled;
    cleanBtn.append(icon(Trash2, 11), document.createTextNode(xCopy.cleanUnavailable));
    cleanBtn.addEventListener("click", () => {
      deps.requestConfirm({
        isPermanent: true,
        getLabel: () =>
          getCopy(deps.getLanguage()).dev.xcode.confirmUnavailable(
            report.unavailableSimulators.length,
            formatBytes(report.unavailableTotalBytes, deps.getLanguage()),
          ),
        getActionLabel: (inProgress) => {
          const c = getCopy(deps.getLanguage()).dev;
          return inProgress ? c.deletingAction : c.deleteAction;
        },
        onConfirm: () => ctx.executeDeleteUnavailableSimulators(),
      });
    });
    actionRow.append(cleanBtn);
    card.append(actionRow);
    target.append(card);
  }

  if (report.runtimes.length > 0) {
    const card = el("section", "aqua-panel");
    const head = el("div", "surface-row");
    const left = el("div", "heading-with-icon");
    left.append(
      el("h3", "section-heading", xCopy.runtimesTitle),
      el("span", "snapshot-count-pill tabular", formatInt(report.runtimes.length, lang)),
    );
    head.append(left);
    card.append(head);

    const maxRuntimeBytes = Math.max(1, ...report.runtimes.map((r) => r.sizeBytes));
    const list = el("div", "dev-sublist");
    for (const rt of report.runtimes) {
      const row = el("div", "subitem-row");
      const top = el("div", "subitem-top");
      const titleGroup = el("div", "item-title-group");
      const nameEl = el("span", "subitem-name", rt.name);
      nameEl.title = `${rt.identifier} (${rt.build})`;
      titleGroup.append(nameEl);
      if (rt.build) {
        titleGroup.append(el("span", "ext-chip", rt.build));
      }

      const right = el("div", "subitem-actions");
      right.append(el("span", "item-size", formatBytes(rt.sizeBytes, lang)));

      const delBtn = el("button", "btn btn-ghost btn-xs");
      delBtn.type = "button";
      delBtn.disabled = disabled;
      delBtn.append(icon(Trash2, 11), document.createTextNode(copy.dev.deleteAction));
      delBtn.addEventListener("click", () => {
        deps.requestConfirm({
          isPermanent: true,
          getLabel: () =>
            getCopy(deps.getLanguage()).dev.xcode.confirmRuntime(
              rt.name,
              formatBytes(rt.sizeBytes, deps.getLanguage()),
            ),
          getActionLabel: (inProgress) => {
            const c = getCopy(deps.getLanguage()).dev;
            return inProgress ? c.deletingAction : c.deleteAction;
          },
          onConfirm: () => ctx.executeDeleteRuntime(rt.identifier, rt.name),
        });
      });
      right.append(delBtn);

      top.append(titleGroup, right);
      row.append(top, createDustBar(rt.sizeBytes, maxRuntimeBytes, "med"));
      list.append(row);
    }

    card.append(list);
    target.append(card);
  }

  if (report.areas.length > 0) {
    const card = el("section", "aqua-panel");
    const head = el("div", "surface-row");
    head.append(
      el("h3", "section-heading", xCopy.areasTitle),
      el("span", "snapshot-count-pill tabular", formatInt(report.areas.length, lang)),
    );
    card.append(head);

    const maxAreaBytes = Math.max(1, ...report.areas.map((a) => a.sizeBytes));
    const list = el("div", "dev-sublist");
    for (const area of report.areas) {
      const row = el("div", "subitem-row");
      const top = el("div", "subitem-top");
      const titleGroup = el("div", "item-title-group");
      titleGroup.append(
        el("span", "dev-eco-badge", xCopy.categoryLabels[area.category] ?? area.category),
        el("span", "subitem-name", area.name),
      );
      titleGroup.title = area.path;
      top.append(titleGroup, el("span", "item-size", formatBytes(area.sizeBytes, lang)));

      const isArchive =
        area.category.toLowerCase().includes("archive") ||
        area.category.toLowerCase().includes("support");

      const bottom = el("div", "subitem-bottom");
      bottom.append(
        el("span", "subitem-reason tabular", formatDays(area.inactiveDays, lang)),
      );

      const actions = el("div", "subitem-actions");
      const revealBtn = el("button", "btn btn-ghost btn-icon-xs");
      revealBtn.type = "button";
      revealBtn.disabled = ctx.isBusy();
      revealBtn.setAttribute("aria-label", copy.items.revealInFinder);
      revealBtn.title = copy.items.revealInFinder;
      revealBtn.append(icon(FolderOpen, 11));
      revealBtn.addEventListener("click", () => {
        void deps.revealInFinder(area.path);
      });

      const trashBtn = el("button", "btn btn-ghost btn-xs");
      trashBtn.type = "button";
      trashBtn.disabled = disabled;
      trashBtn.append(icon(Trash2, 11), document.createTextNode(copy.items.trash));
      trashBtn.addEventListener("click", () => {
        deps.requestConfirm({
          isPermanent: false,
          getLabel: () =>
            getCopy(deps.getLanguage()).dev.xcode.confirmTrashArea(
              area.name,
              formatBytes(area.sizeBytes, deps.getLanguage()),
            ),
          getActionLabel: (inProgress) => {
            const c = getCopy(deps.getLanguage());
            return inProgress ? c.items.moving : c.items.moveToTrash;
          },
          onConfirm: () => ctx.executeTrashXcodeArea(area.path),
        });
      });

      actions.append(revealBtn, trashBtn);
      bottom.append(actions);

      row.append(
        top,
        createDustBar(area.sizeBytes, maxAreaBytes, isArchive ? "med" : "low"),
        bottom,
      );
      list.append(row);
    }

    card.append(list);
    target.append(card);
  }
}
