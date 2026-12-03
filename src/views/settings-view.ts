import { invoke } from "@tauri-apps/api/core";
import {
  Bell,
  ChevronRight,
  Code2,
  Cpu,
  EyeOff,
  FileCode2,
  FolderOpen,
  Globe,
  Power,
  ScanSearch,
  SlidersHorizontal,
  SunMoon,
  Terminal,
} from "lucide";
import { showToast, updateChrome } from "../confirm-bar";
import type { DevPanelController } from "../dev/dev-panel";
import {
  basenameOf,
  createSubViewHeader,
  el,
  icon,
  iconTile,
  normalizeMacPath,
  type SubViewHeader,
} from "../dom";
import { formatInt, getCopy } from "../i18n";
import {
  enqueueConfigSave,
  isMutating,
  sanitizeAiConfigForSave,
  setThemeMode,
  state,
  type ThemeMode,
} from "../state";
import type {
  AiConfig,
  AiProvider,
  AppLanguage,
  ScanItem,
  ScanProfile,
  UserRulesStatus,
} from "../types";

export interface SettingsViewDeps {
  panel: HTMLElement;
  devMountEl: HTMLElement;
  devPanel: DevPanelController;
  onRenderActiveTab: () => void;
  onOpenDevSubView: () => void;
  onExitDevSubView: () => void;
  onCheckUpdates: () => Promise<void>;
  onInstallUpdate: () => Promise<void>;
}

export interface SettingsViewController {
  render: (skipDevRender?: boolean) => void;
  saveLanguagePreference: (language: AppLanguage) => Promise<void>;
  saveScanProfilePreference: (scanProfile: ScanProfile, notifyToast: boolean) => Promise<void>;
}

function createTextField(params: {
  id: string;
  label: string;
  type: "text" | "url" | "password";
  value: string;
  placeholder: string;
  onInput: (value: string) => void;
}): HTMLElement {
  const wrapper = el("div", "field");
  const label = el("label", "field-label", params.label);
  label.htmlFor = params.id;

  const input = el("input", "input");
  input.id = params.id;
  input.name = params.id;
  input.type = params.type;
  input.value = params.value;
  input.placeholder = params.placeholder;
  input.autocomplete = "off";
  input.spellcheck = false;
  input.addEventListener("input", () => {
    params.onInput(input.value);
  });

  wrapper.append(label, input);
  return wrapper;
}

function getAiStatusBadge(draft: AiConfig): { text: string; active: boolean } {
  const copy = getCopy(state.language);
  if (draft.provider === "disabled") {
    return { text: copy.settings.aiStatusOff, active: false };
  }
  if (draft.provider === "externalApi") {
    return { text: copy.settings.aiStatusExternal, active: true };
  }
  const rawModel = draft.ollamaModel?.trim();
  const model = !rawModel || rawModel.toLowerCase() === "auto" ? "Auto" : rawModel;
  return { text: copy.settings.aiStatusOllama(model), active: true };
}

export function createSettingsView(deps: SettingsViewDeps): SettingsViewController {
  let devHeader: SubViewHeader | null = null;
  let profileSaveSeq = 0;

  function ensureDevHeader(): SubViewHeader {
    if (!devHeader) {
      devHeader = createSubViewHeader({
        backBtnId: "dev-back-btn",
        titleIcon: Code2,
        onBack: deps.onExitDevSubView,
      });
    }
    return devHeader;
  }

  async function saveLanguagePreference(language: AppLanguage): Promise<void> {
    state.languageSeq += 1;
    const seq = state.languageSeq;
    state.language = language;
    if (state.settingsDraft) {
      state.settingsDraft.language = language;
    }
    updateChrome();
    deps.onRenderActiveTab();

    if (!state.aiConfig) {
      return;
    }

    try {
      const saved = await enqueueConfigSave((base) => ({ ...base, language }));
      if (seq !== state.languageSeq) {
        return;
      }
      state.language = saved.language;
      if (state.settingsDraft) {
        state.settingsDraft.language = saved.language;
      }

      if (state.summary && state.summary.items.length > 0) {
        const scanGen = state.scanGeneration;
        try {
          const localized = await invoke<ScanItem[]>("localize_scan_items", {
            items: state.summary.items,
            language: saved.language,
          });
          if (
            seq !== state.languageSeq ||
            scanGen !== state.scanGeneration ||
            !state.summary ||
            localized.length === 0
          ) {
            return;
          }
          const localizedByPath = new Map(
            localized.map((item) => [normalizeMacPath(item.path), item]),
          );
          const patchedItems = state.summary.items.map((existing) => {
            const loc = localizedByPath.get(normalizeMacPath(existing.path));
            if (!loc) {
              return existing;
            }
            const locSubByPath = new Map(
              loc.subitems.map((sub) => [normalizeMacPath(sub.path), sub]),
            );
            return {
              ...existing,
              reason: loc.reason,
              subitems: existing.subitems.map((sub) => {
                const locSub = locSubByPath.get(normalizeMacPath(sub.path));
                return locSub ? { ...sub, reason: locSub.reason } : sub;
              }),
            };
          });
          state.summary = {
            ...state.summary,
            items: patchedItems,
          };
        } catch {
          // Keep existing item reasons if localization command fails.
        }
      }

      if (seq === state.languageSeq) {
        deps.onRenderActiveTab();
      }
    } catch (err) {
      if (seq === state.languageSeq) {
        if (state.aiConfig) {
          state.language = state.aiConfig.language;
          if (state.settingsDraft) {
            state.settingsDraft.language = state.aiConfig.language;
          }
        }
        showToast(getCopy(state.language).toasts.settingsSaveError(String(err)));
        deps.onRenderActiveTab();
      }
    }
  }

  async function saveScanProfilePreference(
    scanProfile: ScanProfile,
    notifyToast: boolean,
  ): Promise<void> {
    if (!state.aiConfig) {
      return;
    }
    profileSaveSeq += 1;
    const seq = profileSaveSeq;
    deps.onRenderActiveTab();
    try {
      const saved = await enqueueConfigSave((base) => ({ ...base, scanProfile }));
      const resolved = saved.scanProfile ?? scanProfile;
      if (seq === profileSaveSeq) {
        if (state.settingsDraft) {
          state.settingsDraft.scanProfile = resolved;
        }
        if (notifyToast) {
          const c = getCopy(state.language);
          const label = resolved === "full" ? c.settings.profileFull : c.settings.profileFast;
          showToast(c.toasts.profileSwitched(label));
        }
      }
    } catch (err) {
      if (seq === profileSaveSeq) {
        if (state.settingsDraft && state.aiConfig) {
          state.settingsDraft.scanProfile = state.aiConfig.scanProfile ?? "full";
        }
        showToast(getCopy(state.language).toasts.settingsSaveError(String(err)));
      }
    } finally {
      if (seq === profileSaveSeq) {
        deps.onRenderActiveTab();
      }
    }
  }

  async function openUserRulesFile(): Promise<void> {
    if (state.openingUserRules) {
      return;
    }
    state.openingUserRules = true;
    render();
    try {
      const status = await invoke<UserRulesStatus>("open_user_rules_file");
      state.userRulesStatus = status;
      const toasts = getCopy(state.language).toasts;
      if (status.error) {
        showToast(toasts.rulesError(status.error));
      } else {
        showToast(toasts.rulesOpened);
      }
    } catch (err) {
      showToast(getCopy(state.language).toasts.rulesError(String(err)));
    } finally {
      state.openingUserRules = false;
      render();
    }
  }

  async function reloadUserRules(): Promise<void> {
    if (state.reloadingUserRules) {
      return;
    }
    state.reloadingUserRules = true;
    render();
    try {
      const status = await invoke<UserRulesStatus>("reload_user_rules");
      state.userRulesStatus = status;
      const toasts = getCopy(state.language).toasts;
      if (status.error) {
        showToast(toasts.rulesError(status.error));
      } else {
        showToast(toasts.rulesReloaded(status.customRuleCount));
      }
    } catch (err) {
      showToast(getCopy(state.language).toasts.rulesError(String(err)));
    } finally {
      state.reloadingUserRules = false;
      render();
    }
  }

  async function openLogsFolder(): Promise<void> {
    if (state.openingLogs) {
      return;
    }
    state.openingLogs = true;
    render();
    try {
      await invoke<void>("open_logs_folder");
    } catch (err) {
      showToast(getCopy(state.language).toasts.logsOpenError(String(err)));
    } finally {
      state.openingLogs = false;
      render();
    }
  }

  async function saveMinMbPreference(minMb: number): Promise<void> {
    if (!state.aiConfig) {
      return;
    }
    render();
    try {
      const saved = await enqueueConfigSave((base) => ({ ...base, minMb }));
      if (state.settingsDraft && state.settingsDraft.minMb === minMb) {
        state.settingsDraft.minMb = saved.minMb;
      }
    } catch (err) {
      if (state.settingsDraft && state.aiConfig) {
        state.settingsDraft.minMb = state.aiConfig.minMb;
      }
      showToast(getCopy(state.language).toasts.settingsSaveError(String(err)));
    } finally {
      render();
    }
  }

  async function saveDevToolsEnabledPreference(enabled: boolean): Promise<void> {
    if (!state.aiConfig) {
      return;
    }
    if (!enabled && state.devSubViewOpen) {
      deps.devPanel.deactivate();
      state.devSubViewOpen = false;
    }
    render();
    try {
      const saved = await enqueueConfigSave((base) => ({ ...base, devToolsEnabled: enabled }));
      if (state.settingsDraft && state.settingsDraft.devToolsEnabled === enabled) {
        state.settingsDraft.devToolsEnabled = saved.devToolsEnabled;
      }
      if (!saved.devToolsEnabled && state.devSubViewOpen) {
        deps.devPanel.deactivate();
        state.devSubViewOpen = false;
      }
    } catch (err) {
      if (state.settingsDraft && state.aiConfig) {
        state.settingsDraft.devToolsEnabled = state.aiConfig.devToolsEnabled;
      }
      showToast(getCopy(state.language).toasts.settingsSaveError(String(err)));
    } finally {
      render();
    }
  }

  async function saveLowDiskAlertPreference(enabled: boolean): Promise<void> {
    if (!state.aiConfig) {
      return;
    }
    render();
    try {
      const saved = await enqueueConfigSave((base) => ({
        ...base,
        lowDiskAlertEnabled: enabled,
      }));
      if (state.settingsDraft && state.settingsDraft.lowDiskAlertEnabled === enabled) {
        state.settingsDraft.lowDiskAlertEnabled = saved.lowDiskAlertEnabled;
      }
    } catch (err) {
      if (state.settingsDraft && state.aiConfig) {
        state.settingsDraft.lowDiskAlertEnabled = state.aiConfig.lowDiskAlertEnabled;
      }
      showToast(getCopy(state.language).toasts.settingsSaveError(String(err)));
    } finally {
      render();
    }
  }

  async function toggleAutostart(enabled: boolean): Promise<void> {
    if (state.updatingAutostart) {
      return;
    }
    state.updatingAutostart = true;
    render();

    try {
      state.autostartEnabled = await invoke<boolean>("set_autostart_enabled", { enabled });
    } catch (err) {
      showToast(getCopy(state.language).toasts.autostartError(String(err)));
    } finally {
      state.updatingAutostart = false;
      render();
    }
  }

  async function unignorePath(path: string): Promise<void> {
    try {
      const saved = await invoke<AiConfig>("remove_ignored_path", { path });
      state.aiConfig = saved;
      if (state.settingsDraft) {
        state.settingsDraft.ignoredPaths = [...saved.ignoredPaths];
      }
      showToast(getCopy(state.language).toasts.pathUnignored(basenameOf(path)));
      render();
    } catch (err) {
      showToast(getCopy(state.language).toasts.ignoreError(String(err)));
    }
  }

  async function saveSettings(draft: AiConfig): Promise<void> {
    const cleanDraft = sanitizeAiConfigForSave(draft);
    state.savingSettings = true;
    state.settingsError = null;
    state.settingsDraft = { ...cleanDraft };
    render();

    try {
      const saved = await enqueueConfigSave((base) => ({
        ...base,
        provider: cleanDraft.provider,
        ollamaEndpoint: cleanDraft.ollamaEndpoint,
        ollamaModel: cleanDraft.ollamaModel,
        externalEndpoint: cleanDraft.externalEndpoint,
        externalModel: cleanDraft.externalModel,
        externalApiKey: cleanDraft.externalApiKey,
      }));
      state.settingsDraft = sanitizeAiConfigForSave(saved);
      state.language = saved.language;
      showToast(getCopy(state.language).toasts.settingsSaved);
    } catch (err) {
      state.settingsError = String(err);
    } finally {
      state.savingSettings = false;
      deps.onRenderActiveTab();
    }
  }

  async function detectOllamaModels(draft: AiConfig): Promise<void> {
    const cleanDraft = sanitizeAiConfigForSave(draft);
    state.detectingModels = true;
    state.settingsError = null;
    state.settingsDraft = { ...cleanDraft };
    render();

    try {
      const saved = await enqueueConfigSave((base) => ({
        ...base,
        provider: cleanDraft.provider,
        ollamaEndpoint: cleanDraft.ollamaEndpoint,
        ollamaModel: cleanDraft.ollamaModel,
      }));
      state.settingsDraft = sanitizeAiConfigForSave(saved);

      const models = await invoke<string[]>("list_ollama_models");
      state.installedOllamaModels = models;
      if (models.length > 0 && (!saved.ollamaModel || !models.includes(saved.ollamaModel))) {
        const updated = await enqueueConfigSave((base) => ({
          ...base,
          ollamaModel: models[0],
        }));
        state.settingsDraft = sanitizeAiConfigForSave(updated);
      }
      const copy = getCopy(state.language);
      showToast(
        models.length > 0
          ? copy.toasts.modelsDetected(models.join(", "))
          : copy.toasts.noModelsFound,
      );
    } catch (err) {
      state.settingsError = String(err);
    } finally {
      state.detectingModels = false;
      deps.onRenderActiveTab();
    }
  }

  function render(skipDevRender = false): void {
    const copy = getCopy(state.language);

    if (state.devSubViewOpen) {
      deps.panel.classList.add("is-dev-subview");
      const subHeader = ensureDevHeader();
      subHeader.update({
        backText: copy.settings.backToSettings,
        backDisabled: deps.devPanel.isBusy() || isMutating(),
        titleText: copy.settings.devToolsSection,
      });
      if (
        deps.devMountEl.parentElement !== deps.panel ||
        subHeader.header.parentElement !== deps.panel
      ) {
        deps.panel.replaceChildren(subHeader.header, deps.devMountEl);
      }
      if (!skipDevRender) {
        deps.devPanel.render();
      }
      return;
    }

    const activeEl = document.activeElement;
    const focusedId =
      activeEl instanceof HTMLElement && deps.panel.contains(activeEl) && activeEl.id
        ? activeEl.id
        : null;
    const prevScroll = deps.panel.scrollTop;
    deps.panel.classList.remove("is-dev-subview");
    deps.panel.replaceChildren();

    const cfg = state.aiConfig;
    if (!cfg) {
      const loading = el("div", "empty-state");
      loading.append(el("p", "muted", copy.settings.loading));
      deps.panel.append(loading);
      return;
    }

    if (!state.settingsDraft) {
      state.settingsDraft = sanitizeAiConfigForSave(cfg);
    }
    const draft: AiConfig = state.settingsDraft;

    const root = el("div", "settings-form");

    // 1. General (System Settings Inset Group)
    const generalSection = el("section", "settings-section");
    const generalHead = el("div", "section-header-row");
    generalHead.append(el("h2", "section-label", copy.settings.generalSection));
    const generalGroup = el("div", "inset-group");

    const langRow = el("div", "group-row has-tile setting-inline-row");
    const langLabel = el("label", "group-row-main setting-row-label", copy.settings.languageLabel);
    langLabel.htmlFor = "language-select";
    langLabel.title = copy.settings.languageHint;

    const langSelect = el("select", "select select-compact");
    langSelect.id = "language-select";
    langSelect.name = "language";
    const languages: Array<{ value: AppLanguage; label: string }> = [
      { value: "en", label: "English" },
      { value: "pt-br", label: "Português (BR)" },
      { value: "es", label: "Español" },
    ];
    for (const langOpt of languages) {
      const optEl = el("option", undefined, langOpt.label);
      optEl.value = langOpt.value;
      optEl.selected = draft.language === langOpt.value;
      langSelect.append(optEl);
    }
    langSelect.addEventListener("change", () => {
      void saveLanguagePreference(langSelect.value as AppLanguage);
    });
    langRow.append(iconTile(Globe, "blue"), langLabel, langSelect);

    const appearanceRow = el("div", "group-row has-tile setting-inline-row");
    const appearanceLabel = el("span", "group-row-main setting-row-label", copy.settings.appearance);
    appearanceLabel.title = copy.settings.appearanceHint;

    const themeChips = el("div", "size-chips");
    themeChips.setAttribute("role", "group");
    themeChips.setAttribute("aria-label", copy.settings.appearance);
    const themeOptions: Array<{ value: ThemeMode; label: string }> = [
      { value: "system", label: copy.settings.themeSystem },
      { value: "light", label: copy.settings.themeLight },
      { value: "dark", label: copy.settings.themeDark },
    ];
    for (const opt of themeOptions) {
      const chip = el("button", "size-chip", opt.label);
      const active = state.theme === opt.value;
      chip.id = `theme-chip-${opt.value}`;
      chip.type = "button";
      chip.classList.toggle("is-active", active);
      chip.setAttribute("aria-pressed", String(active));
      chip.addEventListener("click", () => {
        if (state.theme === opt.value) {
          return;
        }
        setThemeMode(opt.value);
        render();
      });
      themeChips.append(chip);
    }
    appearanceRow.append(iconTile(SunMoon, "purple"), appearanceLabel, themeChips);

    const profileRow = el("div", "group-row has-tile setting-inline-row");
    const profileLabel = el("span", "group-row-main setting-row-label", copy.settings.scanProfileLabel);
    profileLabel.title = copy.settings.scanProfileHint;

    const activeProfile: ScanProfile = draft.scanProfile ?? "full";
    const profileChips = el("div", "size-chips");
    profileChips.setAttribute("role", "group");
    profileChips.setAttribute("aria-label", copy.settings.scanProfileAria);
    const profileOptions: Array<{ value: ScanProfile; label: string }> = [
      { value: "fast", label: copy.settings.profileFast },
      { value: "full", label: copy.settings.profileFull },
    ];
    for (const opt of profileOptions) {
      const chip = el("button", "size-chip", opt.label);
      const active = activeProfile === opt.value;
      chip.id = `profile-chip-${opt.value}`;
      chip.type = "button";
      chip.classList.toggle("is-active", active);
      chip.setAttribute("aria-pressed", String(active));
      chip.addEventListener("click", () => {
        if ((draft.scanProfile ?? "full") === opt.value) {
          return;
        }
        draft.scanProfile = opt.value;
        void saveScanProfilePreference(opt.value, false);
      });
      profileChips.append(chip);
    }
    profileRow.append(iconTile(ScanSearch, "indigo"), profileLabel, profileChips);

    const minRow = el("div", "group-row has-tile setting-inline-row");
    const minLabel = el("span", "group-row-main setting-row-label", copy.settings.minFolderSizeShort);
    minLabel.title = copy.settings.minFolderSize;

    const presets = [10, 25, 50, 100];
    const sizeChoices = presets.includes(draft.minMb)
      ? presets
      : [...presets, draft.minMb].sort((a, b) => a - b);
    const sizeChips = el("div", "size-chips");
    sizeChips.setAttribute("role", "group");
    sizeChips.setAttribute("aria-label", copy.settings.minSizeAria);
    for (const mb of sizeChoices) {
      const chip = el("button", "size-chip tabular", `${mb}M`);
      const active = draft.minMb === mb;
      chip.id = `min-mb-chip-${mb}`;
      chip.type = "button";
      chip.classList.toggle("is-active", active);
      chip.setAttribute("aria-pressed", String(active));
      chip.addEventListener("click", () => {
        if (draft.minMb === mb) {
          return;
        }
        draft.minMb = mb;
        void saveMinMbPreference(mb);
      });
      sizeChips.append(chip);
    }
    minRow.append(iconTile(SlidersHorizontal, "teal"), minLabel, sizeChips);

    const autostartRow = el("label", "group-row has-tile toggle-row is-compact");
    autostartRow.htmlFor = "autostart-toggle";
    autostartRow.title = copy.settings.autostartHint;
    const autostartSwitch = el("input", "toggle-switch");
    autostartSwitch.id = "autostart-toggle";
    autostartSwitch.type = "checkbox";
    autostartSwitch.checked = state.autostartEnabled;
    autostartSwitch.disabled = state.updatingAutostart;
    autostartSwitch.addEventListener("change", () => {
      void toggleAutostart(autostartSwitch.checked);
    });
    autostartRow.append(
      iconTile(Power, "green"),
      el("span", "group-row-main setting-row-label", copy.settings.autostartLabel),
      autostartSwitch,
    );

    const alertRow = el("label", "group-row has-tile toggle-row is-compact");
    alertRow.htmlFor = "low-disk-alert-toggle";
    alertRow.title = copy.settings.lowDiskAlertHint;
    const alertSwitch = el("input", "toggle-switch");
    alertSwitch.id = "low-disk-alert-toggle";
    alertSwitch.type = "checkbox";
    alertSwitch.checked = draft.lowDiskAlertEnabled;
    alertSwitch.addEventListener("change", () => {
      draft.lowDiskAlertEnabled = alertSwitch.checked;
      void saveLowDiskAlertPreference(alertSwitch.checked);
    });
    alertRow.append(
      iconTile(Bell, "orange"),
      el("span", "group-row-main setting-row-label", copy.settings.lowDiskAlertShort),
      alertSwitch,
    );

    generalGroup.append(langRow, appearanceRow, profileRow, minRow, autostartRow, alertRow);
    generalSection.append(generalHead, generalGroup);

    // 2. Developer Tools (System Settings Inset Group)
    const devSection = el("section", "settings-section");
    const devHead = el("div", "section-header-row");
    devHead.append(el("h2", "section-label", copy.settings.devToolsSection));
    const devGroup = el("div", "inset-group");

    const devModeRow = el("label", "group-row has-tile toggle-row is-compact");
    devModeRow.htmlFor = "dev-mode-toggle";
    devModeRow.title = copy.settings.devModeHint;
    const devModeSwitch = el("input", "toggle-switch");
    devModeSwitch.id = "dev-mode-toggle";
    devModeSwitch.type = "checkbox";
    devModeSwitch.checked = draft.devToolsEnabled;
    devModeSwitch.addEventListener("change", () => {
      draft.devToolsEnabled = devModeSwitch.checked;
      void saveDevToolsEnabledPreference(devModeSwitch.checked);
    });
    devModeRow.append(
      iconTile(Code2, "indigo"),
      el("span", "group-row-main setting-row-label", copy.settings.devModeLabel),
      devModeSwitch,
    );
    devGroup.append(devModeRow);

    if (draft.devToolsEnabled) {
      const navBtn = el("button", "group-row is-interactive has-tile");
      navBtn.id = "open-dev-tools-btn";
      navBtn.type = "button";
      const navInfo = el("span", "group-row-main");
      navInfo.append(
        el("span", "group-row-title", copy.settings.openDevTools),
        el("span", "group-row-sub", copy.settings.devToolsSubLabel),
      );
      const trailing = el("span", "group-row-trailing");
      const chevron = el("span", "row-chevron");
      chevron.append(icon(ChevronRight, 13));
      trailing.append(chevron);
      navBtn.append(iconTile(Terminal, "blue"), navInfo, trailing);
      navBtn.addEventListener("click", () => {
        deps.onOpenDevSubView();
      });
      devGroup.append(navBtn);
    }
    devSection.append(devHead, devGroup);

    // 3. Advanced (AI, Ignored Folders, Rules & Diagnostics)
    const advancedSection = el("section", "settings-section");
    const advancedHead = el("div", "section-header-row");
    advancedHead.append(el("h2", "section-label", copy.settings.advancedSection));
    const advancedGroup = el("div", "inset-group settings-accordions-group");

    // 3a. Accordion: AI Classification
    const aiDetails = el("details", "aqua-accordion");
    aiDetails.open = state.settingsAiAccordionOpen;
    aiDetails.addEventListener("toggle", () => {
      state.settingsAiAccordionOpen = aiDetails.open;
    });

    const aiSummary = el("summary", "aqua-accordion-summary has-tile");
    const aiMain = el("span", "group-row-main");
    aiMain.append(el("span", "group-row-title", copy.settings.aiAccordionTitle));

    const aiBadgeInfo = getAiStatusBadge(draft);
    const aiRight = el("span", "accordion-right");
    const aiBadge = el(
      "span",
      `accordion-badge${aiBadgeInfo.active ? " is-active" : ""}`,
      aiBadgeInfo.text,
    );
    aiBadge.title = aiBadgeInfo.text;
    const aiChev = el("span", "accordion-chevron");
    aiChev.append(icon(ChevronRight, 13));
    aiRight.append(aiBadge, aiChev);
    aiSummary.append(iconTile(Cpu, "purple"), aiMain, aiRight);

    const aiBody = el("form", "aqua-accordion-body");
    aiBody.addEventListener("submit", (event) => {
      event.preventDefault();
      void saveSettings(draft);
    });

    const providerField = el("div", "field");
    const providerLabel = el("label", "field-label", copy.settings.aiEngineLabel);
    providerLabel.htmlFor = "ai-provider-select";

    const providerSelect = el("select", "select");
    providerSelect.id = "ai-provider-select";
    providerSelect.name = "provider";
    const providerOptions: Array<{ value: AiProvider; text: string }> = [
      { value: "ollama", text: copy.settings.providerOllama },
      { value: "externalApi", text: copy.settings.providerExternal },
      { value: "disabled", text: copy.settings.providerDisabled },
    ];
    for (const opt of providerOptions) {
      const optionEl = el("option", undefined, opt.text);
      optionEl.value = opt.value;
      optionEl.selected = draft.provider === opt.value;
      providerSelect.append(optionEl);
    }
    providerField.append(providerLabel, providerSelect);
    aiBody.append(providerField);

    const dynamicFields = el("div", "settings-fields");

    function renderProviderInputs(): void {
      dynamicFields.replaceChildren();
      if (draft.provider === "ollama") {
        const endpointField = createTextField({
          id: "ollama-endpoint",
          label: copy.settings.ollamaEndpoint,
          type: "url",
          value: draft.ollamaEndpoint,
          placeholder: "http://127.0.0.1:11434",
          onInput: (val) => {
            draft.ollamaEndpoint = val;
          },
        });

        const modelField = el("div", "field");
        const modelLabel = el("label", "field-label", copy.settings.localModel);
        modelLabel.htmlFor = "ollama-model-select";

        const modelSelect = el("select", "select");
        modelSelect.id = "ollama-model-select";
        modelSelect.name = "ollamaModel";

        const candidateModels = new Set<string>(["auto"]);
        if (draft.ollamaModel && draft.ollamaModel !== "auto") {
          candidateModels.add(draft.ollamaModel);
        }
        for (const installed of state.installedOllamaModels) {
          candidateModels.add(installed);
        }

        for (const modelName of candidateModels) {
          const opt = el(
            "option",
            undefined,
            modelName === "auto" ? copy.settings.autoModel : modelName,
          );
          opt.value = modelName;
          opt.selected = draft.ollamaModel === modelName;
          modelSelect.append(opt);
        }
        modelSelect.addEventListener("change", () => {
          draft.ollamaModel = modelSelect.value;
          const badge = getAiStatusBadge(draft);
          aiBadge.textContent = badge.text;
          aiBadge.title = badge.text;
        });
        modelField.append(modelLabel, modelSelect);

        dynamicFields.append(
          endpointField,
          modelField,
          el("p", "muted", copy.settings.ollamaHint),
        );
      } else if (draft.provider === "externalApi") {
        const endpointField = createTextField({
          id: "external-endpoint",
          label: copy.settings.externalEndpoint,
          type: "url",
          value: draft.externalEndpoint,
          placeholder: "https://api.openai.com/v1/chat/completions",
          onInput: (val) => {
            draft.externalEndpoint = val;
          },
        });
        const modelField = createTextField({
          id: "external-model",
          label: copy.settings.model,
          type: "text",
          value: draft.externalModel,
          placeholder: "gpt-4o-mini",
          onInput: (val) => {
            draft.externalModel = val;
          },
        });
        const keyField = createTextField({
          id: "external-key",
          label: copy.settings.apiKey,
          type: "password",
          value: draft.externalApiKey,
          placeholder: "sk-…",
          onInput: (val) => {
            draft.externalApiKey = val;
          },
        });
        dynamicFields.append(endpointField, modelField, keyField);
      } else {
        dynamicFields.append(el("p", "muted", copy.settings.disabledHint));
      }
    }

    const aiActions = el("div", "action-row");
    const detectBtn = el(
      "button",
      "btn btn-secondary btn-xs",
      state.detectingModels ? copy.settings.detecting : copy.settings.detectModels,
    );
    detectBtn.type = "button";
    detectBtn.disabled = state.detectingModels || draft.provider !== "ollama";
    detectBtn.addEventListener("click", () => {
      void detectOllamaModels(draft);
    });

    const saveBtn = el(
      "button",
      "btn btn-primary btn-xs",
      state.savingSettings ? copy.settings.saving : copy.settings.saveSettings,
    );
    saveBtn.type = "submit";
    saveBtn.disabled = state.savingSettings;

    providerSelect.addEventListener("change", () => {
      draft.provider = providerSelect.value as AiProvider;
      state.settingsError = null;
      detectBtn.disabled = state.detectingModels || draft.provider !== "ollama";
      const badge = getAiStatusBadge(draft);
      aiBadge.textContent = badge.text;
      aiBadge.title = badge.text;
      aiBadge.classList.toggle("is-active", badge.active);
      renderProviderInputs();
    });

    renderProviderInputs();
    aiBody.append(dynamicFields);
    if (state.settingsError) {
      aiBody.append(el("p", "inline-error", state.settingsError));
    }
    aiActions.append(detectBtn, saveBtn);
    aiBody.append(aiActions);
    aiDetails.append(aiSummary, aiBody);

    // 4. Accordion: Ignored Folders
    const ignoredDetails = el("details", "aqua-accordion");
    ignoredDetails.open = state.settingsIgnoredAccordionOpen;
    ignoredDetails.addEventListener("toggle", () => {
      state.settingsIgnoredAccordionOpen = ignoredDetails.open;
    });

    const ignoredSummary = el("summary", "aqua-accordion-summary has-tile");
    const ignoredMain = el("span", "group-row-main");
    ignoredMain.append(el("span", "group-row-title", copy.settings.ignoredAccordionTitle));
    const ignoredRight = el("span", "accordion-right");
    ignoredRight.append(
      el("span", "snapshot-count-pill tabular", formatInt(cfg.ignoredPaths.length, state.language)),
    );
    const ignoredChev = el("span", "accordion-chevron");
    ignoredChev.append(icon(ChevronRight, 13));
    ignoredRight.append(ignoredChev);
    ignoredSummary.append(iconTile(EyeOff, "gray"), ignoredMain, ignoredRight);

    const ignoredBody = el("div", "aqua-accordion-body");
    if (cfg.ignoredPaths.length === 0) {
      ignoredBody.append(el("p", "muted", copy.settings.allowlistEmpty));
    } else {
      ignoredBody.append(el("p", "muted", copy.settings.allowlistHint));
      const ignoredList = el("div", "ignored-list");
      for (const ignoredPath of cfg.ignoredPaths) {
        const row = el("div", "ignored-row");
        const info = el("div", "ignored-info");
        const folderName = basenameOf(ignoredPath);
        const nameEl = el("span", "ignored-name", folderName);
        nameEl.title = ignoredPath;
        const pathEl = el("span", "ignored-path", ignoredPath);
        pathEl.title = ignoredPath;
        info.append(nameEl, pathEl);

        const removeBtn = el("button", "btn btn-ghost btn-xs", copy.settings.allowlistRestore);
        removeBtn.type = "button";
        removeBtn.addEventListener("click", () => {
          void unignorePath(ignoredPath);
        });

        row.append(info, removeBtn);
        ignoredList.append(row);
      }
      ignoredBody.append(ignoredList);
    }
    ignoredDetails.append(ignoredSummary, ignoredBody);

    // 5. Accordion: Rules & Diagnostics
    const rulesLogsDetails = el("details", "aqua-accordion");
    rulesLogsDetails.id = "accordion-rules-logs";
    rulesLogsDetails.open = state.settingsRulesLogsAccordionOpen;
    rulesLogsDetails.addEventListener("toggle", () => {
      state.settingsRulesLogsAccordionOpen = rulesLogsDetails.open;
    });

    const rulesLogsSummary = el("summary", "aqua-accordion-summary has-tile");
    const rulesLogsMain = el("span", "group-row-main");
    rulesLogsMain.append(el("span", "group-row-title", copy.settings.rulesLogsAccordionTitle));

    const rulesStatus = state.userRulesStatus;
    const rulesHasError = Boolean(rulesStatus?.error);
    const rulesCount = rulesStatus?.customRuleCount ?? 0;
    const rulesLogsRight = el("span", "accordion-right");
    const rulesBadgeClass = rulesHasError
      ? "accordion-badge is-error"
      : rulesCount > 0
        ? "accordion-badge is-active tabular"
        : "accordion-badge tabular";
    const rulesBadgeText = rulesHasError
      ? copy.settings.rulesBadgeError
      : copy.settings.rulesBadgeCount(rulesCount);
    const rulesBadge = el("span", rulesBadgeClass, rulesBadgeText);
    rulesBadge.title = rulesStatus?.error ?? rulesStatus?.path ?? rulesBadgeText;

    const rulesChev = el("span", "accordion-chevron");
    rulesChev.append(icon(ChevronRight, 13));
    rulesLogsRight.append(rulesBadge, rulesChev);
    rulesLogsSummary.append(iconTile(FileCode2, "teal"), rulesLogsMain, rulesLogsRight);

    const rulesLogsBody = el("div", "aqua-accordion-body");

    const rulesRow = el("div", "diag-row");
    const rulesInfo = el("div", "diag-info");
    const rulesTitleEl = el("span", "diag-title", copy.settings.customRulesTitle);
    rulesTitleEl.title = rulesStatus?.path ?? "user_rules.toml";
    rulesInfo.append(rulesTitleEl);
    const rulesSubEl = el(
      "span",
      "muted diag-sub",
      rulesStatus?.error ? "user_rules.toml" : copy.settings.customRulesCount(rulesCount),
    );
    rulesSubEl.title = rulesStatus?.path ?? "user_rules.toml";
    rulesInfo.append(rulesSubEl);

    const rulesActions = el("div", "diag-actions");
    const openRulesBtn = el("button", "btn btn-ghost btn-xs", copy.settings.customRulesOpen);
    openRulesBtn.id = "open-user-rules-btn";
    openRulesBtn.type = "button";
    openRulesBtn.disabled = state.openingUserRules || state.reloadingUserRules;
    openRulesBtn.addEventListener("click", () => {
      void openUserRulesFile();
    });

    const reloadRulesBtn = el(
      "button",
      "btn btn-secondary btn-xs",
      state.reloadingUserRules
        ? copy.settings.customRulesReloading
        : copy.settings.customRulesReload,
    );
    reloadRulesBtn.id = "reload-user-rules-btn";
    reloadRulesBtn.type = "button";
    reloadRulesBtn.disabled = state.reloadingUserRules || state.openingUserRules;
    reloadRulesBtn.addEventListener("click", () => {
      void reloadUserRules();
    });
    rulesActions.append(openRulesBtn, reloadRulesBtn);
    rulesRow.append(rulesInfo, rulesActions);

    const logsRow = el("div", "diag-row");
    const logsInfo = el("div", "diag-info");
    logsInfo.append(
      el("span", "diag-title", copy.settings.diagnosticLogsTitle),
      el("span", "muted diag-sub", copy.settings.diagnosticLogsHint),
    );
    const logsActions = el("div", "diag-actions");
    const openLogsBtn = el("button", "btn btn-ghost btn-xs");
    openLogsBtn.id = "open-logs-folder-btn";
    openLogsBtn.type = "button";
    openLogsBtn.disabled = state.openingLogs;
    openLogsBtn.append(icon(FolderOpen, 11), document.createTextNode(copy.settings.openLogs));
    openLogsBtn.addEventListener("click", () => {
      void openLogsFolder();
    });
    logsActions.append(openLogsBtn);
    logsRow.append(logsInfo, logsActions);

    rulesLogsBody.append(rulesRow);
    if (rulesStatus?.error) {
      rulesLogsBody.append(el("p", "inline-error rules-error-block", rulesStatus.error));
    }
    rulesLogsBody.append(logsRow);
    rulesLogsDetails.append(rulesLogsSummary, rulesLogsBody);

    advancedGroup.append(aiDetails, ignoredDetails, rulesLogsDetails);
    advancedSection.append(advancedHead, advancedGroup);

    const footer = el("footer", "settings-footer");
    const versionEl = el("span", "settings-version tabular", `Macleaner v${state.appVersion}`);
    versionEl.id = "app-version";

    const hasAvailableUpdate = Boolean(
      state.updateResult?.updateAvailable && state.updateResult.latestVersion,
    );
    const updateTriggerText = state.installingUpdate
      ? state.updateProgressText || copy.header.installingUpdate
      : state.checkingUpdate
        ? copy.header.checkingUpdate
        : hasAvailableUpdate && state.updateResult?.latestVersion
          ? copy.header.installVersion(state.updateResult.latestVersion)
          : copy.settings.checkForUpdates;
    const updateTrigger = el(
      "button",
      `settings-update-link${hasAvailableUpdate ? " has-update" : ""}`,
      updateTriggerText,
    );
    updateTrigger.id = "settings-update-btn";
    updateTrigger.type = "button";
    updateTrigger.disabled = state.checkingUpdate || state.installingUpdate;
    updateTrigger.addEventListener("click", () => {
      if (state.checkingUpdate || state.installingUpdate) {
        return;
      }
      void (hasAvailableUpdate ? deps.onInstallUpdate() : deps.onCheckUpdates());
      render();
    });

    footer.append(versionEl, el("span", "settings-footer-dot", "·"), updateTrigger);

    root.append(generalSection, devSection, advancedSection, footer);
    deps.panel.append(root);
    deps.panel.scrollTop = prevScroll;
    if (focusedId) {
      const restored = deps.panel.querySelector<HTMLElement>(`#${CSS.escape(focusedId)}`);
      restored?.focus({ preventScroll: true });
    }
  }

  return {
    render,
    saveLanguagePreference,
    saveScanProfilePreference,
  };
}
