import { invoke } from "@tauri-apps/api/core";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  History,
  PackageX,
  RefreshCw,
  ScanSearch,
  ShieldAlert,
  Trash2,
  X,
} from "lucide";
import { showToast, updateConfirmBar } from "../confirm-bar";
import { createSubViewHeader, el, icon, iconTile, type SubViewHeader } from "../dom";
import {
  formatBytes,
  formatInt,
  formatSnapshotAge,
  formatSnapshotTimestamp,
  getCopy,
} from "../i18n";
import {
  collectSafeTargets,
  dismissFdaBanner,
  isMutating,
  isScanningAny,
  sanitizeAiConfigForSave,
  state,
  type TabId,
} from "../state";
import { createStorageBreakdownCard } from "../storage-bar";
import type { RiskLevel, ScanItem, ScanProfile, StorageCategoryKey } from "../types";
import type { UninstallerPanelController } from "../uninstaller-panel";

export interface SummaryViewDeps {
  panel: HTMLElement;
  uninstallerMountEl: HTMLElement;
  uninstallerPanel: UninstallerPanelController;
  onRunScan: () => Promise<void>;
  onRequestCleanSafe: (items?: ScanItem[]) => void;
  onRefreshSnapshots: (silent: boolean) => Promise<void>;
  onSaveScanProfile: (profile: ScanProfile, notifyToast: boolean) => Promise<void>;
  onOpenUninstaller: () => void;
  onExitUninstaller: () => void;
  onSelectCategory: (category: StorageCategoryKey) => void;
  onViewAllItems: () => void;
  onInspectItem: (item: ScanItem) => void;
  onSetActiveTab: (tab: TabId) => void;
}

export interface SummaryViewController {
  render: (skipUninstallerRender?: boolean) => void;
  updateProgressText: (text: string) => void;
}

export function createAiRefiningPill(): HTMLElement {
  const copy = getCopy(state.language);
  const pill = el("span", "ai-refining-pill");
  pill.setAttribute("role", "status");
  pill.setAttribute("aria-live", "polite");
  pill.append(
    el("span", "ai-refining-dot"),
    document.createTextNode(copy.summary.aiRefining(state.aiRefiningCount)),
  );
  return pill;
}

function createRiskIconTile(risk: RiskLevel): HTMLElement {
  if (risk === "baixo") {
    return iconTile(CheckCircle2, "green");
  }
  if (risk === "medio") {
    return iconTile(AlertTriangle, "orange");
  }
  return iconTile(ShieldAlert, "red");
}

export function createSummaryView(deps: SummaryViewDeps): SummaryViewController {
  let uninstallerHeader: SubViewHeader | null = null;

  function ensureUninstallerHeader(): SubViewHeader {
    if (!uninstallerHeader) {
      uninstallerHeader = createSubViewHeader({
        backBtnId: "uninstaller-back-btn",
        titleIcon: PackageX,
        onBack: deps.onExitUninstaller,
        refresh: {
          btnId: "uninstaller-refresh-btn",
          onRefresh: () => {
            deps.uninstallerPanel.refresh();
          },
        },
      });
    }
    return uninstallerHeader;
  }

  function buildFdaBanner(): HTMLElement {
    const copy = getCopy(state.language);
    const banner = el("div", "fda-banner");
    banner.setAttribute("role", "status");

    const textEl = el("span", "fda-banner-text", copy.disk.fdaBannerText);
    textEl.title = copy.disk.fdaBannerTooltip;

    const actions = el("div", "fda-banner-actions");
    const grantBtn = el("button", "btn btn-secondary btn-xs", copy.disk.fdaGrantAction);
    grantBtn.id = "fda-grant-btn";
    grantBtn.type = "button";
    grantBtn.addEventListener("click", () => {
      void invoke("open_full_disk_access_settings").catch((err) => {
        showToast(getCopy(state.language).disk.fdaOpenError(String(err)));
      });
    });

    const dismissBtn = el("button", "fda-dismiss-btn");
    dismissBtn.id = "fda-dismiss-btn";
    dismissBtn.type = "button";
    dismissBtn.setAttribute("aria-label", copy.disk.fdaDismissAria);
    dismissBtn.title = copy.disk.fdaDismissAria;
    dismissBtn.append(icon(X, 12));
    dismissBtn.addEventListener("click", () => {
      dismissFdaBanner();
      render();
    });

    actions.append(grantBtn, dismissBtn);
    banner.append(iconTile(ShieldAlert, "orange", 13), textEl, actions);
    return banner;
  }

  function buildDiskHero(): HTMLElement {
    const copy = getCopy(state.language);
    const hero = el("section", "storage-hero");
    const head = el("div", "storage-hero-head");
    head.append(
      el("h2", "storage-hero-volume", state.diskHealth?.volumeName ?? copy.disk.localFallback),
    );

    if (state.diskHealth && state.diskHealth.totalBytes > 0) {
      const { totalBytes, availableBytes, usedBytes, usedPercent } = state.diskHealth;
      const purgeableBytes = Math.max(0, state.diskHealth.purgeableBytes ?? 0);
      const finderAvailableBytes =
        state.diskHealth.finderAvailableBytes > 0
          ? state.diskHealth.finderAvailableBytes
          : Math.min(totalBytes, availableBytes + purgeableBytes);

      const statusMeta = el("span", "disk-status-meta tabular");
      statusMeta.title =
        usedPercent >= 90
          ? copy.disk.critical
          : usedPercent >= 75
            ? copy.disk.warn
            : copy.disk.healthy;
      statusMeta.append(
        el("span", "disk-status-dot"),
        document.createTextNode(copy.disk.usedPct(usedPercent)),
      );
      head.append(statusMeta);

      const metricRow = el("div", "storage-hero-metric");
      metricRow.append(
        el("span", "storage-hero-value tabular", formatBytes(finderAvailableBytes, state.language)),
        el(
          "span",
          "storage-hero-sub tabular",
          copy.disk.availableOf(formatBytes(totalBytes, state.language)),
        ),
      );

      const barTrack = el("div", "disk-bar-track");
      barTrack.setAttribute("aria-hidden", "true");

      const usedPct = Math.max(0, Math.min(100, (usedBytes / totalBytes) * 100));
      const remaining = Math.max(0, 100 - usedPct);
      const rawPurgeablePct = Math.max(0, (purgeableBytes / totalBytes) * 100);
      const purgeablePct =
        purgeableBytes > 0 && remaining > 0
          ? Math.min(remaining, Math.max(1.5, rawPurgeablePct))
          : 0;

      const usedSeg = el("div", "disk-bar-used");
      usedSeg.style.width = `${usedPct.toFixed(2)}%`;
      barTrack.append(usedSeg);

      if (purgeablePct > 0) {
        const purgeableSeg = el("div", "disk-bar-purgeable");
        purgeableSeg.style.width = `${purgeablePct.toFixed(2)}%`;
        barTrack.append(purgeableSeg);
      }

      const legend = el("div", "disk-legend-row tabular");
      const usedLeg = el("span", "disk-legend-item");
      usedLeg.append(
        el("span", "legend-dot is-used"),
        document.createTextNode(`${copy.disk.inUse} ${formatBytes(usedBytes, state.language)}`),
      );
      legend.append(usedLeg);

      if (purgeableBytes > 0) {
        const purgeLeg = el("span", "disk-legend-item");
        purgeLeg.append(
          el("span", "legend-dot is-purgeable"),
          document.createTextNode(
            `${copy.disk.purgeable} ${formatBytes(purgeableBytes, state.language)}`,
          ),
        );
        legend.append(purgeLeg);
      }

      const freeLeg = el("span", "disk-legend-item");
      freeLeg.append(
        el("span", "legend-dot is-free"),
        document.createTextNode(`${copy.disk.free} ${formatBytes(availableBytes, state.language)}`),
      );
      legend.append(freeLeg);

      hero.append(head, metricRow, barTrack, legend);
    } else {
      head.append(el("span", "muted", copy.disk.readingVolume));
      hero.append(head);
    }

    return hero;
  }

  function createProfilePill(extraClass = ""): HTMLButtonElement {
    const copy = getCopy(state.language);
    const activeProfile: ScanProfile =
      state.settingsDraft?.scanProfile ?? state.aiConfig?.scanProfile ?? "full";
    const profileLabel =
      activeProfile === "full" ? copy.settings.profileFull : copy.settings.profileFast;
    const cls = `hero-profile-pill${activeProfile === "full" ? " is-full" : ""}${extraClass ? ` ${extraClass}` : ""}`;
    const profilePill = el("button", cls, profileLabel);
    profilePill.id = "summary-profile-pill";
    profilePill.dataset.focusId = "summary-profile-pill";
    profilePill.type = "button";
    profilePill.disabled = !state.aiConfig || isScanningAny() || isMutating();
    profilePill.title = copy.summary.profileBadgeHint(profileLabel);
    profilePill.setAttribute("aria-label", copy.summary.profileBadgeHint(profileLabel));
    profilePill.addEventListener("click", () => {
      if (!state.aiConfig) {
        return;
      }
      const currentProfile: ScanProfile =
        state.settingsDraft?.scanProfile ?? state.aiConfig.scanProfile ?? "full";
      const nextProfile: ScanProfile = currentProfile === "full" ? "fast" : "full";
      if (!state.settingsDraft) {
        state.settingsDraft = sanitizeAiConfigForSave(state.aiConfig);
      }
      state.settingsDraft.scanProfile = nextProfile;
      void deps.onSaveScanProfile(nextProfile, true);
    });
    return profilePill;
  }

  function buildSmartCleanupSection(): HTMLElement {
    const copy = getCopy(state.language);

    // State 2: During scan — clean translucent glass progress pill
    if (state.scanning) {
      const progressPill = el("div", "scan-progress-pill");
      progressPill.setAttribute("role", "status");
      progressPill.setAttribute("aria-live", "polite");

      const spinner = el("span", "scan-progress-spinner");
      spinner.append(icon(RefreshCw, 14));

      const phaseText = el(
        "span",
        "scan-progress-text",
        state.scanProgressText || copy.summary.startingScan,
      );
      phaseText.id = "scan-progress-desc";

      progressPill.append(spinner, phaseText);
      return progressPill;
    }

    // State 1: Before scan — zero boilerplate, single floating action row
    if (!state.summary) {
      const actionRow = el("div", "hero-action-row");

      const scanBtn = el("button", "btn btn-primary hero-scan-btn");
      scanBtn.type = "button";
      scanBtn.disabled = isScanningAny() || isMutating();
      scanBtn.append(icon(ScanSearch, 15), document.createTextNode(copy.summary.scanDisk));
      scanBtn.addEventListener("click", () => {
        void deps.onRunScan();
      });

      actionRow.append(scanBtn, createProfilePill());
      return actionRow;
    }

    // State 3: After scan — crisp translucent glass summary strip
    const strip = el("section", "inset-group cleanup-summary-strip");

    const topRow = el("div", "cleanup-strip-head");
    const metricGroup = el("div", "cleanup-strip-metrics");
    metricGroup.append(
      el(
        "span",
        "cleanup-total tabular",
        copy.summary.reclaimableLabel(formatBytes(state.summary.totalBytes, state.language)),
      ),
    );
    const metaParts: string[] = [];
    if (state.summary.safeBytes > 0) {
      metaParts.push(copy.summary.safeLabel(formatBytes(state.summary.safeBytes, state.language)));
    }
    metaParts.push(copy.summary.foldersAnalyzed(formatInt(state.summary.itemCount, state.language)));
    metricGroup.append(el("span", "cleanup-strip-sub tabular", metaParts.join(" · ")));

    if (state.aiRefiningCount > 0) {
      metricGroup.append(createAiRefiningPill());
    }

    topRow.append(metricGroup);

    const actionsRow = el("div", "cleanup-strip-actions");
    const safeTargets = collectSafeTargets();

    if (safeTargets.paths.length > 0) {
      const cleanSafeBtn = el("button", "btn btn-primary cleanup-primary-btn tabular");
      cleanSafeBtn.type = "button";
      cleanSafeBtn.disabled = isMutating() || isScanningAny();
      cleanSafeBtn.append(
        icon(Trash2, 14),
        document.createTextNode(copy.summary.cleanSafeCount(safeTargets.paths.length)),
      );
      cleanSafeBtn.addEventListener("click", () => {
        deps.onRequestCleanSafe();
      });
      actionsRow.append(cleanSafeBtn);
    } else {
      const rescanPrimaryBtn = el("button", "btn btn-primary cleanup-primary-btn");
      rescanPrimaryBtn.type = "button";
      rescanPrimaryBtn.disabled = isScanningAny() || isMutating();
      rescanPrimaryBtn.append(icon(ScanSearch, 14), document.createTextNode(copy.summary.rescan));
      rescanPrimaryBtn.addEventListener("click", () => {
        void deps.onRunScan();
      });
      actionsRow.append(rescanPrimaryBtn);
    }

    if (safeTargets.paths.length > 0) {
      const rescanIconBtn = el("button", "cleanup-icon-pill");
      rescanIconBtn.type = "button";
      rescanIconBtn.disabled = isScanningAny() || isMutating();
      rescanIconBtn.title = copy.summary.rescan;
      rescanIconBtn.setAttribute("aria-label", copy.summary.rescan);
      rescanIconBtn.append(icon(RefreshCw, 14));
      rescanIconBtn.addEventListener("click", () => {
        void deps.onRunScan();
      });
      actionsRow.append(rescanIconBtn);
    }

    actionsRow.append(createProfilePill("is-compact"));
    strip.append(topRow, actionsRow);
    return strip;
  }

  function buildUtilitiesSection(): HTMLElement {
    const copy = getCopy(state.language);
    const section = el("section", "settings-section");

    const sectionHead = el("div", "section-header-row");
    sectionHead.append(el("h2", "section-label", copy.summary.utilities));
    section.append(sectionHead);

    const group = el("div", "inset-group");

    // 1. App Uninstaller Row
    const uninstallerRow = el("button", "group-row is-interactive has-tile");
    uninstallerRow.id = "open-uninstaller-btn";
    uninstallerRow.type = "button";

    const uninstallerMain = el("span", "group-row-main");
    uninstallerMain.append(
      el("span", "group-row-title", copy.summary.uninstallerTitle),
      el("span", "group-row-sub", copy.summary.uninstallerSubtitle),
    );

    const uninstallerTrailing = el("span", "group-row-trailing");
    uninstallerTrailing.append(el("kbd", "shortcut-chip", "⌘U"));
    const uChev = el("span", "row-chevron");
    uChev.append(icon(ChevronRight, 13));
    uninstallerTrailing.append(uChev);

    uninstallerRow.append(iconTile(PackageX, "orange"), uninstallerMain, uninstallerTrailing);
    uninstallerRow.addEventListener("click", () => {
      deps.onOpenUninstaller();
    });
    group.append(uninstallerRow);

    // 2. APFS Snapshots Row
    const snapRow = el("div", "group-row has-tile snapshot-header-row");
    const snapMain = el("div", "group-row-main");

    let snapSubText: string;
    if (!state.snapshotsLoaded && state.loadingSnapshots) {
      snapSubText = copy.snapshots.loading;
    } else if (!state.snapshotsSupported) {
      snapSubText = state.snapshotsNote ?? copy.snapshots.unsupported;
    } else if (state.snapshots.length === 0) {
      snapSubText = copy.snapshots.empty;
    } else {
      snapSubText = copy.snapshots.summaryLine(state.snapshots.length);
    }

    snapMain.append(
      el("span", "group-row-title", copy.snapshots.title),
      el("span", "group-row-sub", snapSubText),
    );

    const snapTrailing = el("div", "group-row-trailing snapshot-head-actions");
    if (state.snapshotsLoaded && state.snapshotsSupported) {
      const count = state.snapshots.length;
      const pillClass =
        count > 0 ? "snapshot-count-pill has-items tabular" : "snapshot-count-pill tabular";
      snapTrailing.append(el("span", pillClass, formatInt(count, state.language)));
    }

    const refreshBtn = el("button", "btn btn-ghost btn-icon-xs");
    refreshBtn.type = "button";
    refreshBtn.disabled = state.loadingSnapshots || state.deletingSnapshots;
    refreshBtn.classList.toggle("is-spinning", state.loadingSnapshots);
    refreshBtn.setAttribute("aria-label", copy.snapshots.refreshAria);
    refreshBtn.title = copy.snapshots.refreshAria;
    refreshBtn.append(icon(RefreshCw, 11));
    refreshBtn.addEventListener("click", () => {
      void deps.onRefreshSnapshots(false);
    });
    snapTrailing.append(refreshBtn);

    if (state.snapshotsSupported && state.snapshots.length > 0) {
      const toggleBtn = el("button", "btn btn-ghost btn-xs");
      toggleBtn.type = "button";
      toggleBtn.dataset.focusId = "snapshots-toggle";
      toggleBtn.setAttribute("aria-expanded", String(state.snapshotsExpanded));
      toggleBtn.append(
        icon(state.snapshotsExpanded ? ChevronDown : ChevronRight, 11),
        document.createTextNode(state.snapshotsExpanded ? copy.snapshots.hide : copy.snapshots.show),
      );
      toggleBtn.addEventListener("click", () => {
        state.snapshotsExpanded = !state.snapshotsExpanded;
        render();
      });
      snapTrailing.append(toggleBtn);
    }

    snapRow.append(iconTile(History, "purple"), snapMain, snapTrailing);
    group.append(snapRow);

    if (state.snapshotsSupported && state.snapshots.length > 0 && state.snapshotsExpanded) {
      const drawer = el("div", "group-row snapshots-drawer");
      drawer.append(el("p", "muted", copy.snapshots.hint));

      const list = el("div", "snapshots-list");
      for (const snap of state.snapshots) {
        const row = el("div", "snapshot-row");
        const info = el("div", "snapshot-info");
        const formattedDate = formatSnapshotTimestamp(snap.timestampIso, state.language);
        const age = formatSnapshotAge(snap.timestampIso, state.language);

        const dateEl = el("span", "snapshot-date tabular", formattedDate);
        dateEl.title = snap.id;
        info.append(dateEl);
        if (age) {
          info.append(el("span", "snapshot-meta", `${age} · ${snap.volume}`));
        }

        const delBtn = el("button", "btn btn-ghost btn-xs");
        delBtn.type = "button";
        delBtn.disabled = isMutating() || isScanningAny();
        delBtn.append(icon(Trash2, 11), document.createTextNode(copy.snapshots.remove));
        delBtn.addEventListener("click", () => {
          state.pendingConfirm = {
            kind: "snapshot",
            originTab: "resumo",
            isPermanent: true,
            dateTokens: [snap.dateToken],
            getLabel: () =>
              getCopy(state.language).snapshots.confirmSingle(
                formatSnapshotTimestamp(snap.timestampIso, state.language),
              ),
          };
          updateConfirmBar();
        });

        row.append(info, delBtn);
        list.append(row);
      }
      drawer.append(list);

      if (state.snapshots.length > 1) {
        const footerRow = el("div", "snapshot-footer");
        const clearAllBtn = el("button", "btn btn-secondary btn-xs");
        clearAllBtn.type = "button";
        clearAllBtn.disabled = isMutating() || isScanningAny();
        clearAllBtn.append(icon(Trash2, 11), document.createTextNode(copy.snapshots.clearAll));
        clearAllBtn.addEventListener("click", () => {
          const tokens = state.snapshots.map((snap) => snap.dateToken);
          state.pendingConfirm = {
            kind: "snapshot",
            originTab: "resumo",
            isPermanent: true,
            dateTokens: tokens,
            getLabel: () => getCopy(state.language).snapshots.confirmAll(tokens.length),
          };
          updateConfirmBar();
        });
        footerRow.append(clearAllBtn);
        drawer.append(footerRow);
      }

      group.append(drawer);
    }

    section.append(group);
    return section;
  }

  function buildCulpritsSection(): HTMLElement | null {
    if (!state.summary || state.summary.items.length === 0) {
      return null;
    }
    const copy = getCopy(state.language);
    const section = el("section", "settings-section");

    const head = el("div", "section-header-row");
    head.append(el("h2", "section-label", copy.summary.largestCulprits));
    const seeAllBtn = el("button", "section-link-btn", copy.summary.viewAll);
    seeAllBtn.type = "button";
    seeAllBtn.addEventListener("click", () => {
      deps.onViewAllItems();
    });
    head.append(seeAllBtn);

    const group = el("div", "inset-group villains-list");
    for (const item of state.summary.items.slice(0, 4)) {
      const row = el("button", "group-row is-interactive has-tile villain-row");
      row.type = "button";
      row.title = item.path;

      const main = el("span", "group-row-main");
      main.append(
        el("span", "group-row-title", item.name),
        el("span", "group-row-sub", copy.risk[item.risk]),
      );

      const trailing = el("span", "group-row-trailing");
      trailing.append(el("span", "group-row-value tabular", formatBytes(item.sizeBytes, state.language)));
      const chev = el("span", "row-chevron");
      chev.append(icon(ChevronRight, 13));
      trailing.append(chev);

      row.append(createRiskIconTile(item.risk), main, trailing);
      row.addEventListener("click", () => {
        deps.onInspectItem(item);
      });
      group.append(row);
    }

    section.append(head, group);
    return section;
  }

  function render(skipUninstallerRender = false): void {
    const copy = getCopy(state.language);

    if (state.uninstallerSubViewOpen) {
      deps.panel.classList.add("is-uninstaller-subview");
      const subHeader = ensureUninstallerHeader();
      subHeader.update({
        backText: copy.summary.backToSummary,
        backDisabled: deps.uninstallerPanel.isBusy() || isMutating(),
        titleText: copy.uninstaller.title,
        refreshAria: copy.uninstaller.refreshAria,
        refreshDisabled:
          deps.uninstallerPanel.isLoading() || deps.uninstallerPanel.isBusy() || isMutating(),
        refreshSpinning: deps.uninstallerPanel.isLoading(),
      });
      if (
        deps.uninstallerMountEl.parentElement !== deps.panel ||
        subHeader.header.parentElement !== deps.panel
      ) {
        deps.panel.replaceChildren(subHeader.header, deps.uninstallerMountEl);
      }
      if (!skipUninstallerRender) {
        deps.uninstallerPanel.render();
      }
      return;
    }

    const activeEl = document.activeElement;
    const focusedId =
      activeEl instanceof HTMLElement && deps.panel.contains(activeEl)
        ? (activeEl.dataset.focusId ?? null)
        : null;
    const prevScroll = deps.panel.scrollTop;
    deps.panel.classList.remove("is-uninstaller-subview");
    deps.panel.replaceChildren();

    if (state.fdaGranted === false && !state.fdaDismissed) {
      deps.panel.append(buildFdaBanner());
    }

    deps.panel.append(buildDiskHero(), buildSmartCleanupSection());

    if (state.summary && state.summary.items.length > 0) {
      const breakdownCard = createStorageBreakdownCard({
        summary: state.summary,
        language: state.language,
        onSelectCategory: (category) => {
          deps.onSelectCategory(category);
        },
      });
      if (breakdownCard) {
        deps.panel.append(breakdownCard);
      }
    }

    deps.panel.append(buildUtilitiesSection());

    const culprits = buildCulpritsSection();
    if (culprits) {
      deps.panel.append(culprits);
    }

    deps.panel.scrollTop = prevScroll;
    if (focusedId) {
      const target = deps.panel.querySelector<HTMLElement>(
        `[data-focus-id="${CSS.escape(focusedId)}"]`,
      );
      target?.focus({ preventScroll: true });
    }
  }

  function updateProgressText(text: string): void {
    if (state.activeTab === "resumo" && !state.uninstallerSubViewOpen) {
      const descEl = document.getElementById("scan-progress-desc");
      if (descEl) {
        descEl.textContent = text;
      }
    }
  }

  return {
    render,
    updateProgressText,
  };
}
