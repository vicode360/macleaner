import {
  CheckCircle2,
  FolderGit2,
  FolderOpen,
  FolderPlus,
  ScanSearch,
  Trash2,
  X,
} from "lucide";
import {
  basenameOf,
  createEmptyState,
  createSkeletonList,
  el,
  icon,
  shortenHomePath,
} from "../dom";
import { createDustBar } from "../dust-bar";
import { formatBytes, formatDays, formatInt, getCopy } from "../i18n";
import type { DevTabContext } from "./dev-panel";

export type AgeFilter = "all" | 30 | 90;

export function renderProjectsTab(target: HTMLElement, ctx: DevTabContext): void {
  const { devState, deps } = ctx;
  const lang = deps.getLanguage();
  const copy = getCopy(lang);
  const pCopy = copy.dev.projects;
  const disabled = ctx.isActionDisabled();

  const rootsPanel = el("section", "aqua-panel dev-compact-panel");
  const rootsHead = el("div", "surface-row");
  const rootsTitle = el("div", "heading-with-icon");
  rootsTitle.append(icon(FolderGit2, 13), el("h2", "section-heading", pCopy.rootsTitle));

  const rootsActions = el("div", "dev-inline-actions");
  const addBtn = el("button", "btn btn-ghost btn-xs");
  addBtn.type = "button";
  addBtn.disabled = disabled || devState.pickingRoot;
  addBtn.append(icon(FolderPlus, 11), document.createTextNode(pCopy.addFolder));
  addBtn.addEventListener("click", () => {
    void ctx.pickRootFolder();
  });

  const scanBtn = el("button", "btn btn-secondary btn-xs");
  scanBtn.type = "button";
  scanBtn.disabled = disabled || devState.roots.length === 0;
  scanBtn.append(
    icon(ScanSearch, 11),
    document.createTextNode(devState.loading.projects ? pCopy.scanning : pCopy.scan),
  );
  scanBtn.addEventListener("click", () => {
    if (!deps.isGlobalBusy() && !devState.mutating) {
      deps.clearConfirm();
    }
    void ctx.loadProjects(true);
  });

  rootsActions.append(addBtn, scanBtn);
  rootsHead.append(rootsTitle, rootsActions);
  rootsPanel.append(rootsHead);

  if (devState.roots.length > 0) {
    const chipsWrap = el("div", "dev-roots-chips");
    for (const root of devState.roots) {
      const chip = el("span", "dev-root-chip");
      const shortLabel = el("span", "dev-root-path", shortenHomePath(root));
      shortLabel.title = root;

      const rmBtn = el("button", "dev-chip-remove");
      rmBtn.type = "button";
      rmBtn.disabled = disabled;
      rmBtn.setAttribute("aria-label", pCopy.removeRootAria(basenameOf(root)));
      rmBtn.title = pCopy.removeRootAria(basenameOf(root));
      rmBtn.append(icon(X, 10));
      rmBtn.addEventListener("click", () => {
        void ctx.removeRootFolder(root);
      });

      chip.append(shortLabel, rmBtn);
      chipsWrap.append(chip);
    }
    rootsPanel.append(chipsWrap);
  } else {
    rootsPanel.append(el("p", "muted", pCopy.noRootsHint));
  }

  target.append(rootsPanel);

  if (devState.loading.projects && !devState.projectsReport) {
    target.append(createSkeletonList(4));
    return;
  }

  if (devState.errors.projects && !devState.projectsReport) {
    const errPanel = el("section", "aqua-panel");
    errPanel.append(el("p", "inline-error", copy.dev.loadError(devState.errors.projects)));
    target.append(errPanel);
    return;
  }

  if (devState.roots.length === 0) {
    const cta = el("button", "btn btn-primary");
    cta.type = "button";
    cta.disabled = disabled;
    cta.append(icon(FolderPlus, 13), document.createTextNode(pCopy.addFolder));
    cta.addEventListener("click", () => {
      void ctx.pickRootFolder();
    });
    target.append(createEmptyState(FolderPlus, pCopy.noRootsTitle, pCopy.noRootsDesc, cta));
    return;
  }

  const report = devState.projectsReport;
  if (!report || report.projects.length === 0) {
    target.append(createEmptyState(CheckCircle2, pCopy.emptyTitle, pCopy.emptyDesc, undefined, "ok"));
    return;
  }

  const filterBar = el("div", "items-toolbar");
  const pills = el("div", "filter-pills");
  const filters: Array<{ id: AgeFilter; label: string }> = [
    { id: "all", label: pCopy.filterAll },
    { id: 30, label: pCopy.filter30 },
    { id: 90, label: pCopy.filter90 },
  ];
  for (const f of filters) {
    const pill = el("button", "filter-pill", f.label);
    const active = devState.ageFilter === f.id;
    pill.type = "button";
    pill.classList.toggle("is-active", active);
    pill.setAttribute("aria-pressed", active ? "true" : "false");
    pill.addEventListener("click", () => {
      devState.ageFilter = f.id;
      ctx.render();
    });
    pills.append(pill);
  }
  filterBar.append(pills);

  const bulkThreshold = devState.ageFilter === 90 ? 90 : 30;
  const bulkProjects = report.projects.filter((p) => p.inactiveDays >= bulkThreshold);
  const bulkPaths = bulkProjects.flatMap((p) => p.artifacts.map((a) => a.path));
  const bulkBytes = bulkProjects.reduce((sum, p) => sum + p.totalArtifactBytes, 0);

  if (bulkPaths.length > 0) {
    const bulkBtn = el("button", "btn btn-secondary btn-xs tabular");
    bulkBtn.type = "button";
    bulkBtn.disabled = disabled;
    bulkBtn.append(icon(Trash2, 11), document.createTextNode(pCopy.cleanOlder(bulkThreshold)));
    bulkBtn.addEventListener("click", () => {
      deps.requestConfirm({
        isPermanent: false,
        getLabel: () =>
          getCopy(deps.getLanguage()).dev.projects.confirmTrashBulk(
            bulkPaths.length,
            formatBytes(bulkBytes, deps.getLanguage()),
            bulkThreshold,
          ),
        getActionLabel: (inProgress) => {
          const c = getCopy(deps.getLanguage());
          return inProgress ? c.items.moving : c.items.moveToTrash;
        },
        onConfirm: () => ctx.executeTrashProjectArtifacts(bulkPaths),
      });
    });
    filterBar.append(bulkBtn);
  }
  target.append(filterBar);

  const filteredProjects = report.projects.filter((p) =>
    devState.ageFilter === "all" ? true : p.inactiveDays >= devState.ageFilter,
  );

  if (filteredProjects.length === 0) {
    target.append(createEmptyState(FolderGit2, pCopy.filterEmptyTitle, pCopy.filterEmptyDesc));
    return;
  }

  const filteredTotalBytes = filteredProjects.reduce((sum, p) => sum + p.totalArtifactBytes, 0);
  const metaStrip = el("div", "dev-summary-strip");
  metaStrip.append(
    el(
      "span",
      "muted tabular",
      pCopy.summaryLine(
        formatInt(filteredProjects.length, lang),
        formatBytes(filteredTotalBytes, lang),
      ),
    ),
    el("span", "muted tabular", `${formatInt(report.scanDurationMs, lang)} ms`),
  );
  target.append(metaStrip);

  const maxProjectBytes = Math.max(1, ...filteredProjects.map((p) => p.totalArtifactBytes));
  const list = el("div", "dev-list");

  for (const project of filteredProjects) {
    const row = el("article", "item-row");
    const top = el("div", "item-top");

    const titleGroup = el("div", "item-title-group");
    const ecoBadge = el("span", "dev-eco-badge", project.kind);
    const nameEl = el("span", "item-name", project.name);
    nameEl.title = project.path;
    const ageBadge = el(
      "span",
      "dev-age-chip tabular",
      pCopy.inactiveShort(project.inactiveDays),
    );
    ageBadge.title = formatDays(project.inactiveDays, lang);
    titleGroup.append(ecoBadge, nameEl, ageBadge);

    const rightTop = el("div", "dev-inline-actions");
    rightTop.append(el("span", "item-size", formatBytes(project.totalArtifactBytes, lang)));

    const revealProjectBtn = el("button", "btn btn-ghost btn-icon-xs");
    revealProjectBtn.type = "button";
    revealProjectBtn.disabled = ctx.isBusy();
    revealProjectBtn.setAttribute("aria-label", copy.items.revealInFinder);
    revealProjectBtn.title = copy.items.revealInFinder;
    revealProjectBtn.append(icon(FolderOpen, 11));
    revealProjectBtn.addEventListener("click", () => {
      void deps.revealInFinder(project.path);
    });
    rightTop.append(revealProjectBtn);

    top.append(titleGroup, rightTop);
    row.append(top, createDustBar(project.totalArtifactBytes, maxProjectBytes, "accent"));

    const artifactsWrap = el("div", "dev-artifacts-list");
    for (const artifact of project.artifacts) {
      const artRow = el("div", "dev-artifact-row");
      const artTop = el("div", "subitem-top");
      const artName = el("span", "subitem-name", artifact.name);
      artName.title = artifact.path;

      const artRight = el("div", "subitem-actions");
      artRight.append(el("span", "item-size", formatBytes(artifact.sizeBytes, lang)));

      const artRevealBtn = el("button", "btn btn-ghost btn-icon-xs");
      artRevealBtn.type = "button";
      artRevealBtn.disabled = ctx.isBusy();
      artRevealBtn.setAttribute("aria-label", copy.items.revealInFinder);
      artRevealBtn.title = copy.items.revealInFinder;
      artRevealBtn.append(icon(FolderOpen, 11));
      artRevealBtn.addEventListener("click", () => {
        void deps.revealInFinder(artifact.path);
      });

      const artTrashBtn = el("button", "btn btn-ghost btn-xs");
      artTrashBtn.type = "button";
      artTrashBtn.disabled = disabled;
      artTrashBtn.append(icon(Trash2, 11), document.createTextNode(copy.items.trash));
      artTrashBtn.addEventListener("click", () => {
        deps.requestConfirm({
          isPermanent: false,
          getLabel: () =>
            getCopy(deps.getLanguage()).dev.projects.confirmTrashArtifact(
              artifact.name,
              project.name,
              formatBytes(artifact.sizeBytes, deps.getLanguage()),
            ),
          getActionLabel: (inProgress) => {
            const c = getCopy(deps.getLanguage());
            return inProgress ? c.items.moving : c.items.moveToTrash;
          },
          onConfirm: () => ctx.executeTrashProjectArtifacts([artifact.path]),
        });
      });

      artRight.append(artRevealBtn, artTrashBtn);
      artTop.append(artName, artRight);

      artRow.append(
        artTop,
        createDustBar(
          artifact.sizeBytes,
          Math.max(1, project.totalArtifactBytes),
          "low",
          true,
          project.totalArtifactBytes,
        ),
      );
      artifactsWrap.append(artRow);
    }

    row.append(artifactsWrap);
    list.append(row);
  }

  target.append(list);
}
