import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createAppActions } from "./actions";
import { showToast, syncAtmosphere, updateChrome, updateConfirmBar } from "./confirm-bar";
import { createDevPanel, type DevConfirmRequest } from "./dev/dev-panel";
import { el, mustEl } from "./dom";
import {
  applyTheme,
  isMutating,
  isScanningAny,
  registerBusyHooks,
  state,
  subViewScrollTop,
  tabScrollTop,
  type TabId,
} from "./state";
import type { AiConfig, DiskHealth, UserRulesStatus } from "./types";
import { createUninstallerPanel, type UninstallerConfirmRequest } from "./uninstaller-panel";
import { createItemsView } from "./views/items-view";
import { createSettingsView } from "./views/settings-view";
import { createSummaryView } from "./views/summary-view";

const panelResumo = mustEl<HTMLElement>("panel-resumo");
const panelItens = mustEl<HTMLElement>("panel-itens");
const panelAjustes = mustEl<HTMLElement>("panel-ajustes");
const updateHeaderBtn = mustEl<HTMLButtonElement>("update-header-btn");
const rescanIconBtn = mustEl<HTMLButtonElement>("rescan-icon-btn");
const tabResumoBtn = mustEl<HTMLButtonElement>("tab-resumo");
const tabItensBtn = mustEl<HTMLButtonElement>("tab-itens");
const tabAjustesBtn = mustEl<HTMLButtonElement>("tab-ajustes");
const confirmCancelBtn = mustEl<HTMLButtonElement>("confirm-cancel-btn");
const confirmAcceptBtn = mustEl<HTMLButtonElement>("confirm-accept-btn");
const tabButtons = [tabResumoBtn, tabItensBtn, tabAjustesBtn];

const devMountEl = el("div", "dev-subview-mount");
const uninstallerMountEl = el("div", "dev-subview-mount");

const actions = createAppActions({
  renderActiveTab: () => renderActiveTab(),
  renderSummary: () => summaryView.render(),
  renderItems: () => itemsView.render(),
  updateScanProgress: (text) => summaryView.updateProgressText(text),
});

const devPanel = createDevPanel({
  container: devMountEl,
  isVisible: () => state.activeTab === "ajustes" && state.devSubViewOpen,
  getLanguage: () => state.language,
  isGlobalBusy: () =>
    state.scanning || state.trashing || state.deletingSnapshots || uninstallerPanel.isBusy(),
  requestConfirm: (req: DevConfirmRequest) => {
    state.pendingConfirm = { kind: "dev", originTab: "ajustes", ...req };
    updateConfirmBar();
  },
  clearConfirm: () => {
    if (state.pendingConfirm?.kind === "dev" && !isMutating()) {
      state.pendingConfirm = null;
      updateConfirmBar();
    }
  },
  showToast,
  revealInFinder: actions.revealInFinder,
  onStateChange: () => {
    updateChrome();
    updateConfirmBar();
  },
  onCleaned: actions.handleExternalCleanup,
});

const uninstallerPanel = createUninstallerPanel({
  container: uninstallerMountEl,
  isVisible: () => state.activeTab === "resumo" && state.uninstallerSubViewOpen,
  getLanguage: () => state.language,
  isGlobalBusy: () =>
    state.scanning || state.trashing || state.deletingSnapshots || devPanel.isBusy(),
  requestConfirm: (req: UninstallerConfirmRequest) => {
    state.pendingConfirm = { kind: "uninstaller", originTab: "resumo", ...req };
    updateConfirmBar();
  },
  clearConfirm: (force = false) => {
    if (state.pendingConfirm?.kind === "uninstaller" && (force || !isMutating())) {
      state.pendingConfirm = null;
      updateConfirmBar();
    }
  },
  showToast,
  revealInFinder: actions.revealInFinder,
  onStateChange: () => {
    updateChrome();
    updateConfirmBar();
  },
  onUninstalled: actions.handleExternalCleanup,
});

registerBusyHooks({
  isDevBusy: () => devPanel.isBusy(),
  isDevScanning: () => devPanel.isScanning(),
  isUninstallerBusy: () => uninstallerPanel.isBusy(),
  isUninstallerLoading: () => uninstallerPanel.isLoading(),
});

const settingsView = createSettingsView({
  panel: panelAjustes,
  devMountEl,
  devPanel,
  onRenderActiveTab: () => renderActiveTab(),
  onOpenDevSubView: openDevSubView,
  onExitDevSubView: exitDevSubView,
  onCheckUpdates: actions.checkUpdates,
  onInstallUpdate: actions.installUpdate,
});

const itemsView = createItemsView({
  panel: panelItens,
  onRunScan: actions.runScan,
  onRequestCleanSafe: actions.requestCleanSafeTargets,
  onRevealInFinder: actions.revealInFinder,
  onIgnorePath: actions.ignorePath,
});

const summaryView = createSummaryView({
  panel: panelResumo,
  uninstallerMountEl,
  uninstallerPanel,
  onRunScan: actions.runScan,
  onRequestCleanSafe: actions.requestCleanSafeTargets,
  onRefreshSnapshots: (silent) => actions.refreshSnapshots(silent),
  onSaveScanProfile: (profile, notify) => settingsView.saveScanProfilePreference(profile, notify),
  onOpenUninstaller: openUninstallerSubView,
  onExitUninstaller: exitUninstallerSubView,
  onSelectCategory: (category) => {
    state.riskFilter = "todos";
    state.categoryFilter = category;
    state.searchQuery = "";
    tabScrollTop.itens = 0;
    setActiveTab("itens");
  },
  onViewAllItems: () => {
    state.riskFilter = "todos";
    state.categoryFilter = null;
    state.searchQuery = "";
    tabScrollTop.itens = 0;
    setActiveTab("itens");
  },
  onInspectItem: (item) => {
    state.highlightedItemId = item.id;
    itemsView.scheduleScrollHighlighted();
    if (item.subitems.length > 0) {
      state.expandedItemIds.add(item.id);
    }
    state.riskFilter = "todos";
    state.categoryFilter = null;
    state.searchQuery = "";
    setActiveTab("itens", false);
  },
  onSetActiveTab: setActiveTab,
});

function getTabScrollContainer(tab: TabId): HTMLElement | null {
  if (tab === "resumo") {
    return state.uninstallerSubViewOpen
      ? uninstallerMountEl.querySelector<HTMLElement>(".uninstaller-list")
      : panelResumo;
  }
  if (tab === "itens") {
    return panelItens.querySelector<HTMLElement>(".items-list");
  }
  return state.devSubViewOpen
    ? devMountEl.querySelector<HTMLElement>(".dev-body")
    : panelAjustes;
}

function saveTabScroll(tab: TabId): void {
  const scroller = getTabScrollContainer(tab);
  if (!scroller) {
    return;
  }
  if (tab === "ajustes" && state.devSubViewOpen) {
    subViewScrollTop.dev = scroller.scrollTop;
  } else if (tab === "resumo" && state.uninstallerSubViewOpen) {
    subViewScrollTop.uninstaller = scroller.scrollTop;
  } else {
    tabScrollTop[tab] = scroller.scrollTop;
  }
}

function restoreTabScroll(tab: TabId): void {
  const scroller = getTabScrollContainer(tab);
  if (!scroller) {
    return;
  }
  if (tab === "ajustes" && state.devSubViewOpen) {
    scroller.scrollTop = subViewScrollTop.dev;
  } else if (tab === "resumo" && state.uninstallerSubViewOpen) {
    scroller.scrollTop = subViewScrollTop.uninstaller;
  } else {
    scroller.scrollTop = tabScrollTop[tab];
  }
}

function renderActiveTab(skipDevRender = false, skipUninstallerRender = false): void {
  syncAtmosphere();
  updateChrome();
  updateConfirmBar();
  if (state.activeTab === "resumo") {
    summaryView.render(skipUninstallerRender);
  } else if (state.activeTab === "itens") {
    itemsView.render();
  } else {
    settingsView.render(skipDevRender);
  }
}

function openUninstallerSubView(): void {
  if (state.activeTab === "resumo" && state.uninstallerSubViewOpen) {
    return;
  }
  saveTabScroll(state.activeTab);
  state.uninstallerSubViewOpen = true;
  if (state.pendingConfirm && !isMutating()) {
    state.pendingConfirm = null;
    updateConfirmBar();
  }
  if (state.activeTab !== "resumo") {
    setActiveTab("resumo");
    return;
  }
  summaryView.render(true);
  uninstallerPanel.activate();
  restoreTabScroll("resumo");
}

function exitUninstallerSubView(): void {
  if (!state.uninstallerSubViewOpen || uninstallerPanel.isBusy() || isMutating()) {
    return;
  }
  saveTabScroll("resumo");
  uninstallerPanel.deactivate();
  state.uninstallerSubViewOpen = false;
  summaryView.render();
  restoreTabScroll("resumo");
}

function openDevSubView(): void {
  const enabled = state.settingsDraft?.devToolsEnabled ?? state.aiConfig?.devToolsEnabled ?? false;
  if (!enabled) {
    return;
  }
  saveTabScroll("ajustes");
  state.devSubViewOpen = true;
  if (state.activeTab !== "ajustes") {
    setActiveTab("ajustes");
    return;
  }
  settingsView.render(true);
  devPanel.activate();
  restoreTabScroll("ajustes");
}

function exitDevSubView(): void {
  if (!state.devSubViewOpen || devPanel.isBusy() || isMutating()) {
    return;
  }
  saveTabScroll("ajustes");
  devPanel.deactivate();
  state.devSubViewOpen = false;
  settingsView.render();
  restoreTabScroll("ajustes");
}

function setActiveTab(tab: TabId, preserveScroll = true): void {
  if (tab === "ajustes" && state.activeTab === "ajustes" && state.devSubViewOpen) {
    exitDevSubView();
    return;
  }
  if (tab === "resumo" && state.activeTab === "resumo" && state.uninstallerSubViewOpen) {
    exitUninstallerSubView();
    return;
  }
  saveTabScroll(state.activeTab);
  if (state.activeTab === "resumo" && state.uninstallerSubViewOpen && tab !== "resumo") {
    uninstallerPanel.deactivate();
  }
  state.activeTab = tab;
  for (const btn of tabButtons) {
    const isMatch = btn.dataset.tab === tab;
    btn.classList.toggle("is-active", isMatch);
    btn.setAttribute("aria-selected", String(isMatch));
    btn.tabIndex = isMatch ? 0 : -1;
  }
  panelResumo.hidden = tab !== "resumo";
  panelItens.hidden = tab !== "itens";
  panelAjustes.hidden = tab !== "ajustes";
  if (state.pendingConfirm && state.pendingConfirm.originTab !== tab && !isMutating()) {
    state.pendingConfirm = null;
  }
  const activatingDev = tab === "ajustes" && state.devSubViewOpen;
  const activatingUninstaller = tab === "resumo" && state.uninstallerSubViewOpen;
  renderActiveTab(activatingDev, activatingUninstaller);
  if (activatingDev) {
    devPanel.activate();
  }
  if (activatingUninstaller) {
    uninstallerPanel.activate();
  }
  if (preserveScroll) {
    restoreTabScroll(tab);
  }
}

function wireEvents(): void {
  for (const btn of tabButtons) {
    btn.addEventListener("click", () => {
      const target = btn.dataset.tab as TabId | undefined;
      if (target) {
        setActiveTab(target);
      }
    });
    btn.addEventListener("keydown", (event) => {
      let nextIdx: number | null = null;
      if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
        const idx = tabButtons.indexOf(btn);
        nextIdx =
          (idx + (event.key === "ArrowRight" ? 1 : -1) + tabButtons.length) % tabButtons.length;
      } else if (event.key === "Home") {
        nextIdx = 0;
      } else if (event.key === "End") {
        nextIdx = tabButtons.length - 1;
      }
      if (nextIdx === null) {
        return;
      }
      event.preventDefault();
      const next = tabButtons[nextIdx];
      next.focus();
      const target = next.dataset.tab as TabId | undefined;
      if (target) {
        setActiveTab(target);
      }
    });
  }

  updateHeaderBtn.addEventListener("click", () => {
    if (state.installingUpdate || state.checkingUpdate) {
      return;
    }
    void (state.updateResult?.updateAvailable ? actions.installUpdate() : actions.checkUpdates());
  });

  rescanIconBtn.addEventListener("click", () => {
    void actions.runScan();
  });

  confirmCancelBtn.addEventListener("click", () => {
    state.pendingConfirm = null;
    updateConfirmBar();
  });

  confirmAcceptBtn.addEventListener("click", () => {
    const pending = state.pendingConfirm;
    if (!pending) {
      return;
    }
    if (pending.kind === "trash") {
      void actions.executeTrash(pending.paths);
    } else if (pending.kind === "snapshot") {
      void actions.executeDeleteSnapshots(pending.dateTokens);
    } else {
      void (async () => {
        try {
          await pending.onConfirm();
        } finally {
          if (state.pendingConfirm === pending) {
            state.pendingConfirm = null;
          }
          updateChrome();
          updateConfirmBar();
        }
      })();
    }
  });

  window.addEventListener("focus", () => {
    if (state.fdaGranted === false) {
      void actions.refreshFullDiskAccess();
    }
  });

  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      if (state.pendingConfirm !== null) {
        event.preventDefault();
        if (!isMutating()) {
          state.pendingConfirm = null;
          updateConfirmBar();
        }
        return;
      }
      if (state.activeTab === "itens" && itemsView.handleSearchEscape()) {
        event.preventDefault();
        return;
      }
      if (state.activeTab === "resumo" && state.uninstallerSubViewOpen) {
        event.preventDefault();
        if (!uninstallerPanel.handleSearchEscape()) {
          exitUninstallerSubView();
        }
        return;
      }
      if (state.activeTab === "ajustes" && state.devSubViewOpen) {
        event.preventDefault();
        exitDevSubView();
      }
      return;
    }

    const mod = event.metaKey || event.ctrlKey;
    if (mod && !event.altKey && !event.shiftKey) {
      const key = event.key.toLowerCase();
      if (key === "r") {
        event.preventDefault();
        if (!isScanningAny() && !isMutating()) {
          void actions.runScan();
        }
      } else if (key === "u") {
        event.preventDefault();
        if (!isMutating()) {
          openUninstallerSubView();
        }
      } else if (key === "f") {
        event.preventDefault();
        if (state.activeTab === "resumo" && state.uninstallerSubViewOpen) {
          uninstallerPanel.focusSearch();
        } else {
          setActiveTab("itens");
          itemsView.focusSearch();
        }
      } else if (key === "1") {
        event.preventDefault();
        setActiveTab("resumo");
      } else if (key === "2") {
        event.preventDefault();
        setActiveTab("itens");
      } else if (key === "3") {
        event.preventDefault();
        setActiveTab("ajustes");
      }
    }
  });

  window.addEventListener("focus", () => {
    if (state.fdaGranted === false && !state.fdaDismissed) {
      void actions.refreshFullDiskAccess();
    }
  });

  void listen<string>("tray-action", (event) => {
    const action = event.payload;
    if (action === "scan") {
      if (state.uninstallerSubViewOpen) {
        if (uninstallerPanel.isBusy() || isMutating()) {
          return;
        }
        if (state.activeTab === "resumo") {
          exitUninstallerSubView();
        } else {
          uninstallerPanel.deactivate();
          state.uninstallerSubViewOpen = false;
        }
      }
      if (state.activeTab !== "resumo") {
        setActiveTab("resumo");
      }
      void actions.runScan();
    } else if (action === "uninstaller") {
      if (!isMutating()) {
        openUninstallerSubView();
      }
    } else if (action === "settings") {
      if (state.devSubViewOpen && !devPanel.isBusy() && !isMutating()) {
        if (state.activeTab === "ajustes") {
          exitDevSubView();
          return;
        }
        devPanel.deactivate();
        state.devSubViewOpen = false;
      }
      setActiveTab("ajustes");
    }
  }).catch(() => {
    // Non-fatal in non-Tauri browser preview.
  });
}

async function init(): Promise<void> {
  applyTheme(state.theme);
  wireEvents();
  state.loadingSnapshots = true;
  renderActiveTab();

  const [versionResult, diskResult, configResult, autostartResult, rulesResult] =
    await Promise.allSettled([
      invoke<string>("get_app_version"),
      invoke<DiskHealth>("get_disk_health"),
      invoke<AiConfig>("get_ai_config"),
      invoke<boolean>("get_autostart_enabled"),
      invoke<UserRulesStatus>("get_user_rules_status"),
    ]);

  if (versionResult.status === "fulfilled") {
    state.appVersion = versionResult.value;
  }
  if (diskResult.status === "fulfilled") {
    state.diskHealth = diskResult.value;
  }
  if (configResult.status === "fulfilled") {
    state.aiConfig = configResult.value;
    state.language = configResult.value.language;
  }
  if (autostartResult.status === "fulfilled") {
    state.autostartEnabled = autostartResult.value;
  }
  if (rulesResult.status === "fulfilled") {
    state.userRulesStatus = rulesResult.value;
  }

  renderActiveTab();

  window.requestAnimationFrame(() => {
    void actions.refreshSnapshots(true, true);
    void actions.refreshFullDiskAccess();
  });
}

void init();
