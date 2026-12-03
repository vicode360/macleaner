import { invoke } from "@tauri-apps/api/core";
import { RefreshCw } from "lucide";
import { basenameOf, el, icon, normalizeMacPath } from "../dom";
import { formatBytes, getCopy } from "../i18n";
import type { CleanedPathItem, SubPanelConfirmRequest } from "../state";
import type {
  AppLanguage,
  BrewCleanAction,
  BrewCleanResult,
  DevProject,
  DevProjectsReport,
  DevTrashResult,
  DockerPruneResult,
  DockerPruneScope,
  DockerReport,
  ToolchainsReport,
  XcodeActionResult,
  XcodeReport,
} from "../types";
import { renderDockerTab } from "./docker-tab";
import { renderProjectsTab, type AgeFilter } from "./projects-tab";
import { renderToolsTab } from "./tools-tab";
import { renderXcodeTab } from "./xcode-tab";

export type DevSubTab = "projects" | "xcode" | "docker" | "tools";
export type DevConfirmRequest = SubPanelConfirmRequest;

export interface DevPanelDeps {
  container: HTMLElement;
  isVisible: () => boolean;
  getLanguage: () => AppLanguage;
  isGlobalBusy: () => boolean;
  requestConfirm: (req: DevConfirmRequest) => void;
  clearConfirm: () => void;
  showToast: (message: string) => void;
  revealInFinder: (path: string) => Promise<void>;
  onStateChange: () => void;
  onCleaned: (trashedPaths: string[], cleanedItems?: CleanedPathItem[]) => Promise<void>;
}

export interface DevPanelController {
  activate: () => void;
  deactivate: () => void;
  render: () => void;
  isBusy: () => boolean;
  isScanning: () => boolean;
}

export interface DevPanelState {
  activeSubTab: DevSubTab;
  ageFilter: AgeFilter;
  roots: string[];
  projectsReport: DevProjectsReport | null;
  xcodeReport: XcodeReport | null;
  dockerReport: DockerReport | null;
  toolsReport: ToolchainsReport | null;
  loaded: Record<DevSubTab, boolean>;
  loading: Record<DevSubTab, boolean>;
  errors: Record<DevSubTab, string | null>;
  mutating: boolean;
  pickingRoot: boolean;
  brewPreviewExpanded: boolean;
}

export interface DevTabContext {
  devState: DevPanelState;
  deps: DevPanelDeps;
  isBusy: () => boolean;
  isActionDisabled: () => boolean;
  render: () => void;
  loadProjects: (force?: boolean) => Promise<void>;
  loadDocker: (force?: boolean) => Promise<void>;
  pickRootFolder: () => Promise<void>;
  removeRootFolder: (path: string) => Promise<void>;
  executeTrashProjectArtifacts: (paths: string[]) => Promise<void>;
  executeTrashXcodeArea: (path: string) => Promise<void>;
  executeDeleteUnavailableSimulators: () => Promise<void>;
  executeDeleteRuntime: (identifier: string, name: string) => Promise<void>;
  executeDockerPrune: (scope: DockerPruneScope) => Promise<void>;
  executeBrewClean: (action: BrewCleanAction) => Promise<void>;
  executeTrashToolchainCache: (path: string, name: string) => Promise<void>;
}

export function createDevPanel(deps: DevPanelDeps): DevPanelController {
  const devState: DevPanelState = {
    activeSubTab: "projects",
    ageFilter: "all",
    roots: [],
    projectsReport: null,
    xcodeReport: null,
    dockerReport: null,
    toolsReport: null,
    loaded: { projects: false, xcode: false, docker: false, tools: false },
    loading: { projects: false, xcode: false, docker: false, tools: false },
    errors: { projects: null, xcode: null, docker: null, tools: null },
    mutating: false,
    pickingRoot: false,
    brewPreviewExpanded: false,
  };

  let bodyEl: HTMLElement | null = null;
  let lastRenderedSubTab: DevSubTab = devState.activeSubTab;

  function isBusy(): boolean {
    return devState.mutating || devState.pickingRoot;
  }

  function isScanning(): boolean {
    return (
      devState.loading.projects ||
      devState.loading.xcode ||
      devState.loading.docker ||
      devState.loading.tools
    );
  }

  function isActionDisabled(): boolean {
    return deps.isGlobalBusy() || isBusy() || devState.loading[devState.activeSubTab];
  }

  function notify(originSub?: DevSubTab): void {
    deps.onStateChange();
    if (deps.isVisible() && (!originSub || originSub === devState.activeSubTab)) {
      render();
    }
  }

  async function loadProjects(force = false): Promise<void> {
    if (devState.loading.projects || (!force && devState.loaded.projects)) {
      return;
    }
    devState.loading.projects = true;
    devState.errors.projects = null;
    notify("projects");

    try {
      const roots = await invoke<string[]>("get_dev_project_roots");
      devState.roots = roots;
      if (roots.length === 0) {
        devState.projectsReport = {
          roots: [],
          projects: [],
          totalReclaimableBytes: 0,
          scanDurationMs: 0,
        };
      } else {
        const report = await invoke<DevProjectsReport>("scan_dev_projects");
        devState.roots = report.roots;
        devState.projectsReport = report;
      }
      devState.loaded.projects = true;
    } catch (err) {
      devState.errors.projects = String(err);
      if (force) {
        deps.showToast(getCopy(deps.getLanguage()).dev.projects.scanError(String(err)));
      }
    } finally {
      devState.loading.projects = false;
      notify("projects");
    }
  }

  async function loadXcode(force = false): Promise<void> {
    if (devState.loading.xcode || (!force && devState.loaded.xcode)) {
      return;
    }
    devState.loading.xcode = true;
    devState.errors.xcode = null;
    notify("xcode");

    try {
      devState.xcodeReport = await invoke<XcodeReport>("inspect_xcode");
      devState.loaded.xcode = true;
    } catch (err) {
      devState.errors.xcode = String(err);
      if (force) {
        deps.showToast(getCopy(deps.getLanguage()).dev.xcode.actionError(String(err)));
      }
    } finally {
      devState.loading.xcode = false;
      notify("xcode");
    }
  }

  async function loadDocker(force = false): Promise<void> {
    if (devState.loading.docker || (!force && devState.loaded.docker)) {
      return;
    }
    devState.loading.docker = true;
    devState.errors.docker = null;
    notify("docker");

    try {
      devState.dockerReport = await invoke<DockerReport>("inspect_docker_containers");
      devState.loaded.docker = true;
    } catch (err) {
      devState.errors.docker = String(err);
      if (force) {
        deps.showToast(getCopy(deps.getLanguage()).dev.loadError(String(err)));
      }
    } finally {
      devState.loading.docker = false;
      notify("docker");
    }
  }

  async function loadTools(force = false): Promise<void> {
    if (devState.loading.tools || (!force && devState.loaded.tools)) {
      return;
    }
    devState.loading.tools = true;
    devState.errors.tools = null;
    notify("tools");

    try {
      devState.toolsReport = await invoke<ToolchainsReport>("inspect_dev_toolchains");
      devState.loaded.tools = true;
    } catch (err) {
      devState.errors.tools = String(err);
      if (force) {
        deps.showToast(getCopy(deps.getLanguage()).dev.loadError(String(err)));
      }
    } finally {
      devState.loading.tools = false;
      notify("tools");
    }
  }

  function ensureSubTabLoaded(sub: DevSubTab, force = false): void {
    if (sub === "projects") {
      void loadProjects(force);
    } else if (sub === "xcode") {
      void loadXcode(force);
    } else if (sub === "docker") {
      void loadDocker(force);
    } else {
      void loadTools(force);
    }
  }

  async function pickRootFolder(): Promise<void> {
    if (devState.pickingRoot || devState.mutating || devState.loading.projects) {
      return;
    }
    devState.pickingRoot = true;
    notify("projects");

    let shouldReload = false;
    try {
      const added = await invoke<string | null>("pick_dev_root_folder");
      if (added) {
        deps.showToast(getCopy(deps.getLanguage()).dev.projects.rootAdded(basenameOf(added)));
        shouldReload = true;
      }
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).dev.projects.rootError(String(err)));
    } finally {
      devState.pickingRoot = false;
      notify("projects");
    }
    if (shouldReload) {
      void loadProjects(true);
    }
  }

  async function removeRootFolder(path: string): Promise<void> {
    if (devState.mutating || devState.loading.projects) {
      return;
    }
    if (!deps.isGlobalBusy()) {
      deps.clearConfirm();
    }
    devState.mutating = true;
    notify("projects");

    let shouldReload = false;
    try {
      const nextRoots = await invoke<string[]>("remove_dev_project_root", { path });
      devState.roots = nextRoots;
      deps.showToast(getCopy(deps.getLanguage()).dev.projects.rootRemoved(basenameOf(path)));
      if (nextRoots.length === 0) {
        devState.projectsReport = {
          roots: [],
          projects: [],
          totalReclaimableBytes: 0,
          scanDurationMs: 0,
        };
      } else {
        shouldReload = true;
      }
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).dev.projects.rootError(String(err)));
    } finally {
      devState.mutating = false;
      notify("projects");
    }
    if (shouldReload) {
      void loadProjects(true);
    }
  }

  function reconcileProjectsAfterTrash(trashedPaths: string[]): void {
    if (!devState.projectsReport || trashedPaths.length === 0) {
      return;
    }
    const removed = new Set(trashedPaths.map(normalizeMacPath));
    const nextProjects: DevProject[] = [];
    for (const project of devState.projectsReport.projects) {
      const remainingArtifacts = project.artifacts.filter(
        (a) => !removed.has(normalizeMacPath(a.path)),
      );
      if (remainingArtifacts.length === 0) {
        continue;
      }
      const totalArtifactBytes = remainingArtifacts.reduce((sum, a) => sum + a.sizeBytes, 0);
      nextProjects.push({
        ...project,
        artifacts: remainingArtifacts,
        totalArtifactBytes,
      });
    }
    nextProjects.sort(
      (a, b) => b.totalArtifactBytes - a.totalArtifactBytes || a.name.localeCompare(b.name),
    );
    devState.projectsReport = {
      ...devState.projectsReport,
      projects: nextProjects,
      totalReclaimableBytes: nextProjects.reduce((sum, p) => sum + p.totalArtifactBytes, 0),
    };
  }

  async function executeTrashProjectArtifacts(paths: string[]): Promise<void> {
    if (devState.mutating || paths.length === 0) {
      return;
    }
    devState.mutating = true;
    notify("projects");

    try {
      const sizeByPath = new Map<string, number>();
      if (devState.projectsReport) {
        for (const project of devState.projectsReport.projects) {
          for (const artifact of project.artifacts) {
            sizeByPath.set(normalizeMacPath(artifact.path), artifact.sizeBytes);
          }
        }
      }

      const result = await invoke<DevTrashResult>("trash_dev_project_artifacts", { paths });
      const lang = deps.getLanguage();
      const toasts = getCopy(lang).toasts;

      if (result.trashedPaths.length > 0) {
        const cleanedItems: CleanedPathItem[] = result.trashedPaths.map((p) => ({
          path: p,
          freedBytes: sizeByPath.get(normalizeMacPath(p)) ?? 0,
        }));
        reconcileProjectsAfterTrash(result.trashedPaths);
        await deps.onCleaned(result.trashedPaths, cleanedItems);
      }

      if (result.failed.length > 0 && result.trashedPaths.length === 0) {
        deps.showToast(toasts.trashNoneMoved(result.failed[0].reason));
      } else if (result.failed.length > 0) {
        deps.showToast(toasts.trashPartial(result.trashedPaths.length, result.failed.length));
      } else {
        deps.showToast(toasts.trashMoved(formatBytes(result.freedBytes, lang)));
      }
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).toasts.trashError(String(err)));
    } finally {
      devState.mutating = false;
      notify("projects");
    }
  }

  async function executeTrashXcodeArea(path: string): Promise<void> {
    if (devState.mutating) {
      return;
    }
    devState.mutating = true;
    notify("xcode");

    let shouldReload = false;
    try {
      const result = await invoke<XcodeActionResult>("trash_xcode_items", { paths: [path] });
      const lang = deps.getLanguage();
      const copy = getCopy(lang);
      if (result.failed.length > 0 && result.deletedCount === 0) {
        deps.showToast(copy.toasts.trashNoneMoved(result.failed[0].reason));
      } else {
        deps.showToast(copy.toasts.trashMoved(formatBytes(result.freedBytes, lang)));
        await deps.onCleaned([path], [{ path, freedBytes: result.freedBytes }]);
        shouldReload = true;
      }
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).dev.xcode.actionError(String(err)));
    } finally {
      devState.mutating = false;
      notify("xcode");
    }
    if (shouldReload) {
      void loadXcode(true);
    }
  }

  async function executeDeleteUnavailableSimulators(): Promise<void> {
    if (devState.mutating) {
      return;
    }
    devState.mutating = true;
    notify("xcode");

    let shouldReload = false;
    try {
      const result = await invoke<XcodeActionResult>("delete_unavailable_simulators");
      const lang = deps.getLanguage();
      deps.showToast(
        getCopy(lang).dev.xcode.unavailableCleaned(
          result.deletedCount,
          formatBytes(result.freedBytes, lang),
        ),
      );
      await deps.onCleaned([]);
      shouldReload = true;
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).dev.xcode.actionError(String(err)));
    } finally {
      devState.mutating = false;
      notify("xcode");
    }
    if (shouldReload) {
      void loadXcode(true);
    }
  }

  async function executeDeleteRuntime(identifier: string, name: string): Promise<void> {
    if (devState.mutating) {
      return;
    }
    devState.mutating = true;
    notify("xcode");

    let shouldReload = false;
    try {
      const result = await invoke<XcodeActionResult>("delete_simulator_runtime", { identifier });
      const lang = deps.getLanguage();
      deps.showToast(
        getCopy(lang).dev.xcode.runtimeDeleted(name, formatBytes(result.freedBytes, lang)),
      );
      await deps.onCleaned([]);
      shouldReload = true;
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).dev.xcode.actionError(String(err)));
    } finally {
      devState.mutating = false;
      notify("xcode");
    }
    if (shouldReload) {
      void loadXcode(true);
    }
  }

  async function executeDockerPrune(scope: DockerPruneScope): Promise<void> {
    if (devState.mutating) {
      return;
    }
    devState.mutating = true;
    notify("docker");

    let shouldReload = false;
    try {
      const result = await invoke<DockerPruneResult>("prune_docker_scope", { scope });
      const lang = deps.getLanguage();
      deps.showToast(
        getCopy(lang).dev.docker.pruneSuccess(formatBytes(result.reclaimedBytes, lang)),
      );
      await deps.onCleaned([]);
      shouldReload = true;
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).dev.docker.pruneError(String(err)));
    } finally {
      devState.mutating = false;
      notify("docker");
    }
    if (shouldReload) {
      void loadDocker(true);
    }
  }

  async function executeBrewClean(action: BrewCleanAction): Promise<void> {
    if (devState.mutating) {
      return;
    }
    devState.mutating = true;
    notify("tools");

    let shouldReload = false;
    try {
      const result = await invoke<BrewCleanResult>("run_homebrew_clean", { action });
      const lang = deps.getLanguage();
      const label = action === "cleanup" ? "brew cleanup" : "brew autoremove";
      deps.showToast(
        getCopy(lang).dev.tools.brewSuccess(label, formatBytes(result.freedBytes, lang)),
      );
      await deps.onCleaned([]);
      shouldReload = true;
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).dev.tools.brewError(String(err)));
    } finally {
      devState.mutating = false;
      notify("tools");
    }
    if (shouldReload) {
      void loadTools(true);
    }
  }

  async function executeTrashToolchainCache(path: string, name: string): Promise<void> {
    if (devState.mutating) {
      return;
    }
    devState.mutating = true;
    notify("tools");

    let shouldReload = false;
    try {
      const freed = await invoke<number>("trash_dev_toolchain_cache", { path });
      const lang = deps.getLanguage();
      deps.showToast(getCopy(lang).dev.tools.cacheTrashed(name, formatBytes(freed, lang)));
      await deps.onCleaned([path], [{ path, freedBytes: freed }]);
      shouldReload = true;
    } catch (err) {
      deps.showToast(getCopy(deps.getLanguage()).toasts.trashError(String(err)));
    } finally {
      devState.mutating = false;
      notify("tools");
    }
    if (shouldReload) {
      void loadTools(true);
    }
  }

  const tabCtx: DevTabContext = {
    devState,
    deps,
    isBusy,
    isActionDisabled,
    render,
    loadProjects,
    loadDocker,
    pickRootFolder,
    removeRootFolder,
    executeTrashProjectArtifacts,
    executeTrashXcodeArea,
    executeDeleteUnavailableSimulators,
    executeDeleteRuntime,
    executeDockerPrune,
    executeBrewClean,
    executeTrashToolchainCache,
  };

  function render(): void {
    const copy = getCopy(deps.getLanguage());
    const prevScroll =
      bodyEl && lastRenderedSubTab === devState.activeSubTab ? bodyEl.scrollTop : 0;

    deps.container.replaceChildren();

    const toolbar = el("div", "dev-toolbar");
    const subnav = el("div", "dev-subnav");
    subnav.setAttribute("role", "tablist");
    subnav.setAttribute("aria-label", copy.tabs.dev);
    const subTabs: Array<{ id: DevSubTab; label: string }> = [
      { id: "projects", label: copy.dev.subtabs.projects },
      { id: "xcode", label: copy.dev.subtabs.xcode },
      { id: "docker", label: copy.dev.subtabs.docker },
      { id: "tools", label: copy.dev.subtabs.tools },
    ];

    const switchSubTab = (targetSub: DevSubTab, focusTarget = false): void => {
      if (devState.activeSubTab !== targetSub) {
        devState.activeSubTab = targetSub;
        if (!isBusy() && !deps.isGlobalBusy()) {
          deps.clearConfirm();
        }
        render();
        ensureSubTabLoaded(targetSub, false);
      }
      if (focusTarget) {
        const nextBtn = deps.container.querySelector<HTMLButtonElement>(
          `.dev-subpill[data-subtab="${targetSub}"]`,
        );
        nextBtn?.focus();
      }
    };

    for (const sub of subTabs) {
      const btn = el("button", "filter-pill dev-subpill", sub.label);
      const isSelected = devState.activeSubTab === sub.id;
      btn.id = `dev-subtab-${sub.id}`;
      btn.type = "button";
      btn.dataset.subtab = sub.id;
      btn.setAttribute("role", "tab");
      btn.tabIndex = isSelected ? 0 : -1;
      btn.setAttribute("aria-selected", String(isSelected));
      btn.setAttribute("aria-controls", "dev-subpanel");
      btn.classList.toggle("is-active", isSelected);
      btn.addEventListener("click", () => {
        switchSubTab(sub.id, false);
      });
      btn.addEventListener("keydown", (event) => {
        let nextIdx: number | null = null;
        if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
          const idx = subTabs.findIndex((s) => s.id === sub.id);
          const delta = event.key === "ArrowRight" ? 1 : -1;
          nextIdx = (idx + delta + subTabs.length) % subTabs.length;
        } else if (event.key === "Home") {
          nextIdx = 0;
        } else if (event.key === "End") {
          nextIdx = subTabs.length - 1;
        }
        if (nextIdx === null) {
          return;
        }
        event.preventDefault();
        switchSubTab(subTabs[nextIdx].id, true);
      });
      subnav.append(btn);
    }

    const refreshBtn = el("button", "btn btn-ghost btn-icon-xs");
    refreshBtn.type = "button";
    const activeLoading = devState.loading[devState.activeSubTab];
    refreshBtn.disabled =
      activeLoading || devState.mutating || devState.pickingRoot || deps.isGlobalBusy();
    refreshBtn.classList.toggle("is-spinning", activeLoading);
    refreshBtn.setAttribute("aria-label", copy.dev.refreshAria);
    refreshBtn.title = copy.dev.refreshAria;
    refreshBtn.append(icon(RefreshCw, 11));
    refreshBtn.addEventListener("click", () => {
      if (!deps.isGlobalBusy() && !devState.mutating) {
        deps.clearConfirm();
      }
      ensureSubTabLoaded(devState.activeSubTab, true);
    });

    toolbar.append(subnav, refreshBtn);

    const body = el("div", "dev-body");
    body.id = "dev-subpanel";
    body.setAttribute("role", "tabpanel");
    body.setAttribute("aria-labelledby", `dev-subtab-${devState.activeSubTab}`);
    if (devState.activeSubTab === "projects") {
      renderProjectsTab(body, tabCtx);
    } else if (devState.activeSubTab === "xcode") {
      renderXcodeTab(body, tabCtx);
    } else if (devState.activeSubTab === "docker") {
      renderDockerTab(body, tabCtx);
    } else {
      renderToolsTab(body, tabCtx);
    }

    deps.container.append(toolbar, body);
    bodyEl = body;
    lastRenderedSubTab = devState.activeSubTab;
    body.scrollTop = prevScroll;
  }

  function activate(): void {
    render();
    ensureSubTabLoaded(devState.activeSubTab, false);
  }

  function deactivate(): void {
    if (!isBusy() && !deps.isGlobalBusy()) {
      deps.clearConfirm();
    }
  }

  return {
    activate,
    deactivate,
    render,
    isBusy,
    isScanning,
  };
}
