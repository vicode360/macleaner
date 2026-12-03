import { Box, RefreshCw, ShieldAlert, Trash2 } from "lucide";
import { createEmptyState, createSkeletonList, el, icon } from "../dom";
import { createDustBar } from "../dust-bar";
import { formatBytes, formatInt, getCopy } from "../i18n";
import type { DevTabContext } from "./dev-panel";

export function renderDockerTab(target: HTMLElement, ctx: DevTabContext): void {
  const { devState, deps } = ctx;
  const lang = deps.getLanguage();
  const copy = getCopy(lang);
  const dCopy = copy.dev.docker;
  const disabled = ctx.isActionDisabled();

  if (devState.loading.docker && !devState.dockerReport) {
    target.append(createSkeletonList(4));
    return;
  }

  if (devState.errors.docker && !devState.dockerReport) {
    const errPanel = el("section", "aqua-panel");
    errPanel.append(el("p", "inline-error", copy.dev.loadError(devState.errors.docker)));
    target.append(errPanel);
    return;
  }

  const report = devState.dockerReport;
  if (!report || !report.installed) {
    target.append(createEmptyState(Box, dCopy.notInstalledTitle, dCopy.notInstalledDesc));
    return;
  }

  if (!report.daemonRunning) {
    const retryBtn = el("button", "btn btn-secondary btn-xs");
    retryBtn.type = "button";
    retryBtn.disabled = devState.loading.docker || ctx.isBusy() || deps.isGlobalBusy();
    retryBtn.append(icon(RefreshCw, 11), document.createTextNode(dCopy.retry));
    retryBtn.addEventListener("click", () => {
      void ctx.loadDocker(true);
    });
    const empty = createEmptyState(
      Box,
      dCopy.stoppedTitle,
      dCopy.stoppedDesc(report.engineName || "Docker"),
      retryBtn,
      "warn",
    );
    if (report.error) {
      empty.insertBefore(el("p", "inline-error", report.error), retryBtn);
    }
    target.append(empty);
    return;
  }

  const engineCard = el("section", "aqua-panel dev-compact-panel");
  const engineHead = el("div", "surface-row");
  const engineTitle = el("div", "heading-with-icon");
  engineTitle.append(
    icon(Box, 13),
    el("h2", "section-heading", report.engineName || "Docker"),
  );
  if (report.orbstackDetected) {
    engineTitle.append(el("span", "ai-chip", "OrbStack"));
  }
  engineHead.append(
    engineTitle,
    el("span", "reclaim-safe", formatBytes(report.totalReclaimableBytes, lang)),
  );

  const statsRow = el("div", "dev-summary-strip");
  statsRow.append(
    el(
      "span",
      "muted tabular",
      `${dCopy.footprintLabel}: ${formatBytes(report.diskFootprintBytes, lang)}`,
    ),
    el("span", "muted", dCopy.reclaimableLabel),
  );
  engineCard.append(engineHead, statsRow);
  target.append(engineCard);

  const resCard = el("section", "aqua-panel");
  resCard.append(el("h3", "section-heading", dCopy.resourcesTitle));

  const maxBytes = Math.max(
    1,
    ...report.resources.map((r) => Math.max(r.sizeBytes, r.reclaimableBytes)),
  );
  const list = el("div", "dev-sublist");

  for (const row of report.resources) {
    const kindLabel = dCopy.kindLabels[row.kind] ?? row.kind;
    const item = el("div", "subitem-row");
    const top = el("div", "subitem-top");
    const titleGroup = el("div", "item-title-group");
    titleGroup.append(el("span", "subitem-name", kindLabel));
    if (row.totalCount > 0) {
      titleGroup.append(
        el(
          "span",
          "ext-chip",
          dCopy.activeOfTotal(
            formatInt(row.activeCount, lang),
            formatInt(row.totalCount, lang),
          ),
        ),
      );
    }
    top.append(titleGroup, el("span", "item-size", formatBytes(row.sizeBytes, lang)));

    const dust = createDustBar(
      row.readOnly ? row.sizeBytes : row.reclaimableBytes,
      maxBytes,
      row.readOnly ? "high" : row.reclaimableBytes > 0 ? "med" : "low",
    );

    const bottom = el("div", "subitem-bottom");

    if (row.readOnly) {
      const noteWrap = el("div", "dev-readonly-wrap");
      const badge = el("span", "readonly-badge");
      badge.append(icon(ShieldAlert, 10), document.createTextNode(dCopy.readOnlyBadge));
      noteWrap.append(badge, el("span", "subitem-reason", dCopy.volumesSafetyNote));
      bottom.append(noteWrap);
    } else {
      const reclaimLabel =
        row.reclaimableBytes > 0
          ? dCopy.reclaimablePct(
              formatBytes(row.reclaimableBytes, lang),
              Math.round(row.reclaimablePercent),
            )
          : dCopy.cleanStatus;
      bottom.append(el("span", "subitem-reason tabular", reclaimLabel));

      if (row.pruneScope !== null && row.reclaimableBytes > 0) {
        const scope = row.pruneScope;
        const pruneBtn = el("button", "btn btn-ghost btn-xs");
        pruneBtn.type = "button";
        pruneBtn.disabled = disabled;
        pruneBtn.append(icon(Trash2, 11), document.createTextNode(dCopy.clean));
        pruneBtn.addEventListener("click", () => {
          deps.requestConfirm({
            isPermanent: true,
            getLabel: () => {
              const c = getCopy(deps.getLanguage()).dev.docker;
              const localizedKind = c.kindLabels[row.kind] ?? row.kind;
              return c.confirmPrune(
                localizedKind,
                formatBytes(row.reclaimableBytes, deps.getLanguage()),
              );
            },
            getActionLabel: (inProgress) => {
              const c = getCopy(deps.getLanguage()).dev;
              return inProgress ? c.cleaningAction : c.cleanAction;
            },
            onConfirm: () => ctx.executeDockerPrune(scope),
          });
        });
        bottom.append(pruneBtn);
      }
    }

    item.append(top, dust, bottom);
    list.append(item);
  }

  resCard.append(list);
  target.append(resCard);
}
