import {
  AlertTriangle,
  ArrowUpCircle,
  FolderSearch,
  HardDrive,
  RefreshCw,
  SlidersHorizontal,
  Sparkles,
  Trash2,
} from "lucide";
import { el, icon, mustEl } from "./dom";
import { formatInt, getCopy } from "./i18n";
import { getBusyHooks, isMutating, isScanningAny, state, type TabId } from "./state";

const TAB_INDEX: Record<TabId, number> = {
  resumo: 0,
  itens: 1,
  ajustes: 2,
};

interface ChromeNodes {
  brandIconSlot: HTMLElement;
  updateHeaderBtn: HTMLButtonElement;
  updateLabel: Text;
  rescanIconBtn: HTMLButtonElement;
  tabListEl: HTMLElement;
  tabResumoBtn: HTMLButtonElement;
  tabResumoLabel: HTMLElement;
  tabItensBtn: HTMLButtonElement;
  tabItensLabel: HTMLElement;
  tabItensCount: HTMLElement;
  tabAjustesBtn: HTMLButtonElement;
  tabAjustesLabel: HTMLElement;
  confirmBar: HTMLElement;
  confirmPermanentBadge: HTMLElement;
  confirmPermanentText: Text;
  confirmMessage: HTMLElement;
  confirmCancelBtn: HTMLButtonElement;
  confirmAcceptBtn: HTMLButtonElement;
  confirmAcceptLabel: Text;
  confirmAcceptMode: "trash" | "permanent";
  toastEl: HTMLElement;
}

let chromeNodes: ChromeNodes | null = null;
let toastTimer: number | undefined;
let confirmReturnFocusEl: HTMLElement | null = null;

function ensureChromeNodes(): ChromeNodes {
  if (chromeNodes) {
    return chromeNodes;
  }

  const brandIconSlot = mustEl<HTMLElement>("brand-icon-slot");
  if (brandIconSlot.childElementCount === 0) {
    brandIconSlot.append(icon(Sparkles, 14));
  }

  const updateHeaderBtn = mustEl<HTMLButtonElement>("update-header-btn");
  const updateLabel = document.createTextNode("");
  updateHeaderBtn.replaceChildren(icon(ArrowUpCircle, 12), updateLabel);

  const rescanIconBtn = mustEl<HTMLButtonElement>("rescan-icon-btn");
  if (rescanIconBtn.childElementCount === 0) {
    rescanIconBtn.append(icon(RefreshCw, 14));
  }

  const tabListEl = mustEl<HTMLElement>("tab-list");
  const tabResumoBtn = mustEl<HTMLButtonElement>("tab-resumo");
  const tabResumoLabel = el("span");
  tabResumoBtn.replaceChildren(icon(HardDrive, 13), tabResumoLabel);

  const tabItensBtn = mustEl<HTMLButtonElement>("tab-itens");
  const tabItensLabel = el("span");
  const tabItensCount = el("span", "tab-count");
  tabItensCount.hidden = true;
  tabItensBtn.replaceChildren(icon(FolderSearch, 13), tabItensLabel, tabItensCount);

  const tabAjustesBtn = mustEl<HTMLButtonElement>("tab-ajustes");
  const tabAjustesLabel = el("span");
  tabAjustesBtn.replaceChildren(icon(SlidersHorizontal, 13), tabAjustesLabel);

  const confirmBar = mustEl<HTMLElement>("confirm-bar");
  const confirmPermanentBadge = mustEl<HTMLElement>("confirm-permanent-badge");
  const confirmPermanentText = document.createTextNode("");
  confirmPermanentBadge.replaceChildren(icon(AlertTriangle, 11), confirmPermanentText);

  const confirmMessage = mustEl<HTMLElement>("confirm-message");
  const confirmCancelBtn = mustEl<HTMLButtonElement>("confirm-cancel-btn");
  const confirmAcceptBtn = mustEl<HTMLButtonElement>("confirm-accept-btn");
  const confirmAcceptLabel = document.createTextNode("");
  confirmAcceptBtn.replaceChildren(icon(Trash2, 12), confirmAcceptLabel);

  const toastEl = mustEl<HTMLElement>("toast");

  chromeNodes = {
    brandIconSlot,
    updateHeaderBtn,
    updateLabel,
    rescanIconBtn,
    tabListEl,
    tabResumoBtn,
    tabResumoLabel,
    tabItensBtn,
    tabItensLabel,
    tabItensCount,
    tabAjustesBtn,
    tabAjustesLabel,
    confirmBar,
    confirmPermanentBadge,
    confirmPermanentText,
    confirmMessage,
    confirmCancelBtn,
    confirmAcceptBtn,
    confirmAcceptLabel,
    confirmAcceptMode: "trash",
    toastEl,
  };
  return chromeNodes;
}

export function showToast(message: string): void {
  const { toastEl } = ensureChromeNodes();
  if (toastTimer !== undefined) {
    window.clearTimeout(toastTimer);
  }
  toastEl.textContent = message;
  toastEl.hidden = false;
  toastEl.classList.add("is-open");
  toastTimer = window.setTimeout(() => {
    toastEl.classList.remove("is-open");
    toastEl.hidden = true;
    toastTimer = undefined;
  }, 3400);
}

export function syncAtmosphere(): void {
  const used = state.diskHealth?.usedPercent ?? 0;
  const health = used >= 90 ? "critical" : used >= 75 ? "warn" : "healthy";
  if (document.body.dataset.health !== health) {
    document.body.dataset.health = health;
  }
}

export function updateChrome(): void {
  const nodes = ensureChromeNodes();
  const copy = getCopy(state.language);
  const hooks = getBusyHooks();
  const mutating = isMutating();
  const scanning = isScanningAny();

  if (document.documentElement.lang !== copy.htmlLang) {
    document.documentElement.lang = copy.htmlLang;
  }
  nodes.tabListEl.setAttribute("aria-label", copy.tabs.navLabel);
  nodes.tabListEl.style.setProperty("--active-idx", String(TAB_INDEX[state.activeTab]));

  nodes.rescanIconBtn.disabled = scanning || mutating;
  nodes.rescanIconBtn.classList.toggle("is-spinning", state.scanning);
  nodes.rescanIconBtn.setAttribute("aria-label", copy.header.rescanAria);
  nodes.rescanIconBtn.title = copy.summary.scanDisk;

  const hasAvailableUpdate = Boolean(
    state.updateResult?.updateAvailable && state.updateResult.latestVersion,
  );
  const showHeaderUpdate = state.installingUpdate || hasAvailableUpdate;
  nodes.updateHeaderBtn.hidden = !showHeaderUpdate;
  nodes.updateHeaderBtn.disabled = state.checkingUpdate || state.installingUpdate;
  nodes.updateHeaderBtn.setAttribute("aria-label", copy.header.checkUpdateTitle);
  if (state.installingUpdate) {
    const label = state.updateProgressText || copy.header.installingUpdate;
    nodes.updateLabel.data = label;
    nodes.updateHeaderBtn.classList.add("has-update");
    nodes.updateHeaderBtn.title = label;
  } else if (hasAvailableUpdate && state.updateResult?.latestVersion) {
    nodes.updateLabel.data = copy.header.installVersion(state.updateResult.latestVersion);
    nodes.updateHeaderBtn.classList.add("has-update");
    nodes.updateHeaderBtn.title = copy.toasts.updateAvailable(
      state.updateResult.latestVersion,
      state.appVersion,
    );
  } else {
    nodes.updateLabel.data = "";
    nodes.updateHeaderBtn.classList.remove("has-update");
    nodes.updateHeaderBtn.title = copy.header.checkUpdateTitle;
  }

  nodes.tabResumoLabel.textContent = copy.tabs.resumo;
  nodes.tabItensLabel.textContent = copy.tabs.itens;
  nodes.tabAjustesLabel.textContent = copy.tabs.ajustes;

  nodes.tabResumoBtn.tabIndex = state.activeTab === "resumo" ? 0 : -1;
  nodes.tabItensBtn.tabIndex = state.activeTab === "itens" ? 0 : -1;
  nodes.tabAjustesBtn.tabIndex = state.activeTab === "ajustes" ? 0 : -1;

  const count = state.summary?.items.length ?? 0;
  nodes.tabItensCount.textContent = count > 99 ? "99+" : formatInt(count, state.language);
  nodes.tabItensCount.hidden = count === 0;

  const devBackBtn = document.getElementById("dev-back-btn") as HTMLButtonElement | null;
  if (devBackBtn) {
    devBackBtn.disabled = hooks.isDevBusy() || mutating;
  }

  const uninstallerBackBtn = document.getElementById(
    "uninstaller-back-btn",
  ) as HTMLButtonElement | null;
  if (uninstallerBackBtn) {
    uninstallerBackBtn.disabled = hooks.isUninstallerBusy() || mutating;
  }

  const uninstallerRefreshBtn = document.getElementById(
    "uninstaller-refresh-btn",
  ) as HTMLButtonElement | null;
  if (uninstallerRefreshBtn) {
    const loading = hooks.isUninstallerLoading();
    uninstallerRefreshBtn.disabled = loading || hooks.isUninstallerBusy() || mutating;
    uninstallerRefreshBtn.classList.toggle("is-spinning", loading);
  }
}

function setConfirmAcceptMode(nodes: ChromeNodes, mode: "trash" | "permanent"): void {
  if (nodes.confirmAcceptMode === mode) {
    return;
  }
  nodes.confirmAcceptMode = mode;
  nodes.confirmAcceptBtn.replaceChildren(
    icon(mode === "permanent" ? AlertTriangle : Trash2, 12),
    nodes.confirmAcceptLabel,
  );
}

export function updateConfirmBar(): void {
  const nodes = ensureChromeNodes();
  const copy = getCopy(state.language);
  const hooks = getBusyHooks();
  const wasOpen = !nodes.confirmBar.hidden;
  nodes.confirmCancelBtn.textContent = copy.items.cancel;

  if (!state.pendingConfirm) {
    nodes.confirmBar.classList.remove("is-open", "is-permanent");
    nodes.confirmBar.hidden = true;
    nodes.confirmPermanentBadge.hidden = true;
    document.documentElement.style.removeProperty("--toast-bottom");
    document.documentElement.style.removeProperty("--confirm-bar-h");
    nodes.confirmAcceptBtn.disabled = false;
    nodes.confirmCancelBtn.disabled = false;
    setConfirmAcceptMode(nodes, "trash");
    nodes.confirmAcceptLabel.data = copy.items.moveToTrash;
    if (wasOpen) {
      const returnTarget = confirmReturnFocusEl;
      confirmReturnFocusEl = null;
      if (returnTarget && returnTarget.isConnected) {
        returnTarget.focus({ preventScroll: true });
      }
    }
    return;
  }

  if (!wasOpen) {
    const activeEl = document.activeElement;
    confirmReturnFocusEl =
      activeEl instanceof HTMLElement && !nodes.confirmBar.contains(activeEl) ? activeEl : null;
  }

  const pending = state.pendingConfirm;
  const busy = isMutating();
  let actionLabel: string;
  if (pending.kind === "snapshot") {
    actionLabel = state.deletingSnapshots ? copy.snapshots.removing : copy.snapshots.confirmAction;
  } else if (pending.kind === "dev") {
    actionLabel = pending.getActionLabel(hooks.isDevBusy());
  } else if (pending.kind === "uninstaller") {
    actionLabel = pending.getActionLabel(hooks.isUninstallerBusy());
  } else {
    actionLabel = state.trashing ? copy.items.moving : copy.items.moveToTrash;
  }

  nodes.confirmBar.classList.toggle("is-permanent", pending.isPermanent);
  if (pending.isPermanent) {
    nodes.confirmPermanentText.data = copy.confirm.permanentWarning;
    nodes.confirmPermanentBadge.hidden = false;
  } else {
    nodes.confirmPermanentBadge.hidden = true;
  }

  nodes.confirmMessage.textContent = pending.getLabel();
  nodes.confirmAcceptBtn.disabled = busy || isScanningAny();
  nodes.confirmCancelBtn.disabled = busy;
  setConfirmAcceptMode(nodes, pending.isPermanent ? "permanent" : "trash");
  nodes.confirmAcceptLabel.data = actionLabel;

  nodes.confirmBar.hidden = false;
  nodes.confirmBar.classList.add("is-open");
  const barHeight = nodes.confirmBar.offsetHeight;
  if (barHeight > 0) {
    document.documentElement.style.setProperty("--confirm-bar-h", `${barHeight}px`);
  }
  const offset = barHeight > 0 ? barHeight + 22 : 96;
  document.documentElement.style.setProperty("--toast-bottom", `${offset}px`);
  if (!wasOpen) {
    nodes.confirmCancelBtn.focus({ preventScroll: true });
  }
}
