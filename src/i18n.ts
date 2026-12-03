import type { AppLanguage, RiskLevel, StorageCategoryKey } from "./types";

export interface CopyBundle {
  htmlLang: string;
  locale: string;
  tabs: {
    resumo: string;
    itens: string;
    dev: string;
    ajustes: string;
    navLabel: string;
  };
  confirm: {
    permanentWarning: string;
  };
  header: {
    updateIdle: string;
    checkingUpdate: string;
    installingUpdate: string;
    downloadingPct: (pct: number) => string;
    installVersion: (ver: string) => string;
    checkUpdateTitle: string;
    rescanAria: string;
  };
  disk: {
    localFallback: string;
    readingVolume: string;
    healthy: string;
    warn: string;
    critical: string;
    freeOf: (free: string, total: string) => string;
    availableOf: (total: string) => string;
    usedPct: (pct: number) => string;
    inUse: string;
    purgeable: string;
    free: string;
    fdaBannerText: string;
    fdaBannerTooltip: string;
    fdaGrantAction: string;
    fdaDismissAria: string;
    fdaOpenError: (err: string) => string;
  };
  summary: {
    smartCleanup: string;
    readyToScan: string;
    foldersAnalyzed: (count: string) => string;
    idleHint: string;
    scanDisk: string;
    rescan: string;
    scanning: string;
    startingScan: string;
    scanningPath: (path: string) => string;
    aiRefining: (count: number) => string;
    cleanSafeCount: (count: number) => string;
    safeLabel: (size: string) => string;
    reclaimableLabel: (size: string) => string;
    largestCulprits: string;
    utilities: string;
    viewAll: string;
    uninstallerTitle: string;
    uninstallerSubtitle: string;
    backToSummary: string;
    profileBadgeHint: (profile: string) => string;
  };
  storage: {
    title: string;
    clickToFilter: string;
    categories: Record<StorageCategoryKey, string>;
    hardlinksDedup: (count: string, saved: string) => string;
  };
  items: {
    emptyTitle: string;
    emptyDesc: string;
    searchPlaceholder: string;
    searchAria: string;
    clearSearchAria: string;
    sortAria: string;
    sortLargest: string;
    sortOldest: string;
    sortSafest: string;
    filterAll: string;
    filterOrphan: string;
    orphanBadge: string;
    aiChip: string;
    clearCategoryFilterAria: string;
    cleanSafe: string;
    filterEmptyTitle: string;
    filterEmptyDesc: string;
    resetFilters: string;
    filesCount: (count: string) => string;
    cleanableNote: (size: string) => string;
    subfoldersCount: (count: number) => string;
    hide: string;
    revealInFinder: string;
    ignoreAlways: string;
    trash: string;
    confirmTrashItem: (name: string, size: string) => string;
    confirmTrashSafe: (count: number, size: string) => string;
    cancel: string;
    moveToTrash: string;
    moving: string;
  };
  snapshots: {
    title: string;
    refreshAria: string;
    loading: string;
    unsupported: string;
    empty: string;
    summaryLine: (count: number) => string;
    hint: string;
    show: string;
    hide: string;
    clearAll: string;
    remove: string;
    removing: string;
    confirmSingle: (date: string) => string;
    confirmAll: (count: number) => string;
    confirmAction: string;
  };
  risk: Record<RiskLevel, string>;
  settings: {
    loading: string;
    languageLabel: string;
    languageHint: string;
    appearance: string;
    appearanceHint: string;
    themeSystem: string;
    themeLight: string;
    themeDark: string;
    checkForUpdates: string;
    autostartLabel: string;
    autostartHint: string;
    lowDiskAlertShort: string;
    lowDiskAlertHint: string;
    devToolsSection: string;
    generalSection: string;
    advancedSection: string;
    devModeLabel: string;
    devModeHint: string;
    openDevTools: string;
    devToolsSubLabel: string;
    backToSettings: string;
    aiAccordionTitle: string;
    aiStatusOllama: (model: string) => string;
    aiStatusExternal: string;
    aiStatusOff: string;
    ignoredAccordionTitle: string;
    allowlistEmpty: string;
    allowlistHint: string;
    allowlistRestore: string;
    minFolderSize: string;
    minFolderSizeShort: string;
    minSizeAria: string;
    aiEngineLabel: string;
    providerOllama: string;
    providerExternal: string;
    providerDisabled: string;
    ollamaEndpoint: string;
    localModel: string;
    autoModel: string;
    ollamaHint: string;
    externalEndpoint: string;
    model: string;
    apiKey: string;
    disabledHint: string;
    detectModels: string;
    detecting: string;
    saveSettings: string;
    saving: string;
    scanProfileLabel: string;
    scanProfileHint: string;
    scanProfileAria: string;
    profileFast: string;
    profileFull: string;
    rulesLogsAccordionTitle: string;
    rulesBadgeCount: (count: number) => string;
    rulesBadgeError: string;
    customRulesTitle: string;
    customRulesCount: (count: number) => string;
    customRulesOpen: string;
    customRulesReload: string;
    customRulesReloading: string;
    diagnosticLogsTitle: string;
    diagnosticLogsHint: string;
    openLogs: string;
  };
  toasts: {
    diskError: (err: string) => string;
    scanComplete: (size: string) => string;
    scanFailed: (err: string) => string;
    trashNoneMoved: (reason: string) => string;
    trashPartial: (moved: number, failed: number) => string;
    trashMoved: (size: string) => string;
    trashError: (err: string) => string;
    revealError: (err: string) => string;
    pathIgnored: (name: string) => string;
    pathUnignored: (name: string) => string;
    ignoreError: (err: string) => string;
    autostartError: (err: string) => string;
    snapshotsLoadError: (err: string) => string;
    snapshotsDeleted: (count: number) => string;
    snapshotsPartial: (deleted: number, failed: number) => string;
    snapshotsCancelled: string;
    snapshotsError: (err: string) => string;
    updateError: (err: string) => string;
    updateInstalling: string;
    updateRestarting: string;
    updateAvailable: (latest: string, current: string) => string;
    updateLatest: (version: string) => string;
    settingsSaved: string;
    settingsSaveError: (err: string) => string;
    modelsDetected: (list: string) => string;
    noModelsFound: string;
    rulesOpened: string;
    rulesReloaded: (count: number) => string;
    rulesError: (err: string) => string;
    logsOpenError: (err: string) => string;
    profileSwitched: (profile: string) => string;
  };
  days: {
    today: string;
    oneDay: string;
    nDays: (n: string) => string;
  };
  dev: {
    subtabs: {
      projects: string;
      xcode: string;
      docker: string;
      tools: string;
    };
    refreshAria: string;
    loadError: (err: string) => string;
    cleanAction: string;
    cleaningAction: string;
    deleteAction: string;
    deletingAction: string;
    runAction: string;
    runningAction: string;
    projects: {
      rootsTitle: string;
      addFolder: string;
      scan: string;
      scanning: string;
      removeRootAria: (name: string) => string;
      noRootsHint: string;
      noRootsTitle: string;
      noRootsDesc: string;
      filterAll: string;
      filter30: string;
      filter90: string;
      cleanOlder: (days: number) => string;
      emptyTitle: string;
      emptyDesc: string;
      filterEmptyTitle: string;
      filterEmptyDesc: string;
      summaryLine: (count: string, size: string) => string;
      inactiveShort: (days: number) => string;
      confirmTrashArtifact: (artifact: string, project: string, size: string) => string;
      confirmTrashBulk: (count: number, size: string, days: number) => string;
      rootAdded: (name: string) => string;
      rootRemoved: (name: string) => string;
      rootError: (err: string) => string;
      scanError: (err: string) => string;
    };
    xcode: {
      notInstalledTitle: string;
      notInstalledDesc: string;
      summaryTitle: string;
      allCleanTitle: string;
      allCleanDesc: string;
      unavailableTitle: string;
      unavailableDesc: string;
      cleanUnavailable: string;
      runtimesTitle: string;
      areasTitle: string;
      categoryLabels: Record<string, string>;
      moreCount: (n: number) => string;
      confirmUnavailable: (count: number, size: string) => string;
      confirmRuntime: (name: string, size: string) => string;
      confirmTrashArea: (name: string, size: string) => string;
      unavailableCleaned: (count: number, size: string) => string;
      runtimeDeleted: (name: string, size: string) => string;
      actionError: (err: string) => string;
    };
    docker: {
      notInstalledTitle: string;
      notInstalledDesc: string;
      stoppedTitle: string;
      stoppedDesc: (engine: string) => string;
      retry: string;
      footprintLabel: string;
      reclaimableLabel: string;
      resourcesTitle: string;
      activeOfTotal: (active: string, total: string) => string;
      reclaimablePct: (size: string, pct: number) => string;
      clean: string;
      cleanStatus: string;
      readOnlyBadge: string;
      volumesSafetyNote: string;
      kindLabels: Record<string, string>;
      confirmPrune: (kindLabel: string, size: string) => string;
      pruneSuccess: (size: string) => string;
      pruneError: (err: string) => string;
    };
    tools: {
      brewTitle: string;
      dryRunBadge: string;
      brewNotInstalled: string;
      brewClean: string;
      brewOutdatedSummary: (count: string, size: string) => string;
      showPreview: (count: number) => string;
      hidePreview: string;
      runCleanup: string;
      autoremoveTitle: (count: number) => string;
      runAutoremove: string;
      cachesTitle: string;
      cachesEmpty: string;
      confirmBrewCleanup: (size: string) => string;
      confirmBrewAutoremove: (count: number) => string;
      confirmTrashCache: (name: string, size: string) => string;
      brewSuccess: (action: string, size: string) => string;
      brewError: (err: string) => string;
      cacheTrashed: (name: string, size: string) => string;
    };
  };
  uninstaller: {
    title: string;
    refreshAria: string;
    loading: string;
    loadError: (err: string) => string;
    retry: string;
    searchPlaceholder: string;
    searchAria: string;
    clearSearchAria: string;
    sortAria: string;
    sortLargest: string;
    sortName: string;
    summaryLine: (count: number, size: string) => string;
    emptyTitle: string;
    emptyDesc: string;
    searchEmptyTitle: string;
    searchEmptyDesc: string;
    resetSearch: string;
    runningBadge: string;
    runningTooltip: string;
    calculatingSize: string;
    leftoversSummary: (count: number, size: string) => string;
    leftoversCountOnly: (count: number) => string;
    appOnly: string;
    appBundleBadge: string;
    appBundleLockedAria: string;
    leftoverToggleAria: (name: string) => string;
    expandAppAria: (name: string, expanded: boolean) => string;
    noLeftoversFound: string;
    moveToTrashWithSize: (size: string) => string;
    confirmUninstall: (name: string, leftoverCount: number, size: string, isRunning: boolean) => string;
    uninstallSuccess: (name: string, size: string) => string;
    uninstallPartial: (name: string, moved: number, failed: number) => string;
    uninstallAppFailed: (name: string, reason: string) => string;
    uninstallAppFailedWithLeftovers: (name: string, reason: string, movedLeftovers: number) => string;
    uninstallUnknownFailure: string;
    uninstallError: (err: string) => string;
    dismissErrorAria: string;
    kindLabels: Record<string, string>;
  };
}

const BUNDLES: Record<AppLanguage, CopyBundle> = {
  "pt-br": {
    htmlLang: "pt-BR",
    locale: "pt-BR",
    tabs: {
      resumo: "Resumo",
      itens: "Itens",
      dev: "Ferramentas Dev",
      ajustes: "Ajustes",
      navLabel: "Navegação principal",
    },
    confirm: {
      permanentWarning: "Ação permanente — não vai para a Lixeira",
    },
    header: {
      updateIdle: "Atualizar",
      checkingUpdate: "Checando…",
      installingUpdate: "Atualizando…",
      downloadingPct: (pct) => `Baixando ${pct}%…`,
      installVersion: (ver) => `Instalar v${ver}`,
      checkUpdateTitle: "Verificar atualizações",
      rescanAria: "Escanear disco novamente",
    },
    disk: {
      localFallback: "Disco Local",
      readingVolume: "Lendo volume…",
      healthy: "Saudável",
      warn: "Atenção",
      critical: "Crítico",
      freeOf: (free, total) => `${free} livres de ${total}`,
      availableOf: (total) => `disponíveis de ${total}`,
      usedPct: (pct) => `${pct}% usado`,
      inUse: "Em uso",
      purgeable: "Purgável",
      free: "Livre",
      fdaBannerText: "Sem Acesso Total ao Disco — alguns caches protegidos",
      fdaBannerTooltip:
        "Conceda Acesso Total ao Disco nos Ajustes do Sistema para varrer caches de Mail, Safari e pastas protegidas.",
      fdaGrantAction: "Conceder",
      fdaDismissAria: "Dispensar aviso de Acesso Total ao Disco",
      fdaOpenError: (err) => `Erro ao abrir Ajustes de Acesso Total ao Disco: ${err}`,
    },
    summary: {
      smartCleanup: "Limpeza Inteligente",
      readyToScan: "Pronto para escanear",
      foldersAnalyzed: (count) => `${count} pastas pesadas analisadas`,
      idleHint: "Varre caches, Xcode, navegadores e subpastas com envio seguro à Lixeira.",
      scanDisk: "Escanear Disco",
      rescan: "Reescanear",
      scanning: "Escaneando…",
      startingScan: "Iniciando varredura…",
      scanningPath: (path) => `Escaneando ${path}…`,
      aiRefining: (count) =>
        count === 1 ? "IA refinando 1 item…" : `IA refinando ${count} itens…`,
      cleanSafeCount: (count) => `Limpar Seguros (${count})`,
      safeLabel: (size) => `${size} seguros`,
      reclaimableLabel: (size) => `${size} recuperáveis`,
      largestCulprits: "Maiores Vilões",
      utilities: "Utilitários",
      viewAll: "Ver todos",
      uninstallerTitle: "Desinstalador de Apps",
      uninstallerSubtitle: "Remove apps + sobras em ~/Library",
      backToSummary: "Resumo",
      profileBadgeHint: (profile) => `Perfil de scan: ${profile} (clique para alternar)`,
    },
    storage: {
      title: "Distribuição de Espaço",
      clickToFilter: "Clique para filtrar",
      categories: {
        developer: "Desenvolvedor",
        orphan: "Desinstalados",
        browser: "Navegadores",
        ai: "Modelos IA",
        apps: "Apps",
        other: "Caches e Logs",
      },
      hardlinksDedup: (count, saved) =>
        `${count} hardlinks deduplicados · ${saved} não contados em dobro`,
    },
    items: {
      emptyTitle: "Nenhum scan realizado",
      emptyDesc: "Execute uma varredura para listar as pastas pesadas e subpastas.",
      searchPlaceholder: "Buscar pastas…",
      searchAria: "Buscar pastas",
      clearSearchAria: "Limpar busca",
      sortAria: "Ordenar itens",
      sortLargest: "Maiores",
      sortOldest: "Mais antigos",
      sortSafest: "Mais seguros",
      filterAll: "Todos",
      filterOrphan: "Desinstalados",
      orphanBadge: "Desinstalado",
      aiChip: "IA",
      clearCategoryFilterAria: "Remover filtro de categoria",
      cleanSafe: "Limpar Seguros",
      filterEmptyTitle: "Nenhum item neste filtro",
      filterEmptyDesc: "Tente outro filtro, categoria ou termo de busca.",
      resetFilters: "Limpar filtros",
      filesCount: (count) => `${count} arq`,
      cleanableNote: (size) => ` · ${size} limpáveis`,
      subfoldersCount: (count) => `Subpastas (${count})`,
      hide: "Ocultar",
      revealInFinder: "Mostrar no Finder",
      ignoreAlways: "Ignorar sempre",
      trash: "Lixeira",
      confirmTrashItem: (name, size) => `Mover "${name}" (${size}) para a Lixeira?`,
      confirmTrashSafe: (count, size) => `Mover ${count} itens seguros (${size}) para a Lixeira?`,
      cancel: "Cancelar",
      moveToTrash: "Mover para Lixeira",
      moving: "Movendo…",
    },
    snapshots: {
      title: "Snapshots APFS",
      refreshAria: "Atualizar snapshots APFS",
      loading: "Verificando snapshots locais do Time Machine…",
      unsupported: "Snapshots APFS locais estão disponíveis apenas no macOS.",
      empty: "Nenhum snapshot local do Time Machine encontrado.",
      summaryLine: (count) =>
        count === 1
          ? "1 snapshot local do Time Machine ocupando Dados do Sistema."
          : `${count} snapshots locais do Time Machine ocupando Dados do Sistema.`,
      hint: "Snapshots locais do Time Machine inflam Dados do Sistema. A remoção é permanente.",
      show: "Ver",
      hide: "Ocultar",
      clearAll: "Limpar todos",
      remove: "Remover",
      removing: "Removendo…",
      confirmSingle: (date) => `Remover permanentemente o snapshot APFS de ${date}?`,
      confirmAll: (count) => `Remover permanentemente ${count} snapshots APFS locais?`,
      confirmAction: "Remover Snapshot",
    },
    risk: {
      baixo: "Baixo",
      medio: "Médio",
      alto: "Alto",
    },
    settings: {
      loading: "Carregando ajustes…",
      languageLabel: "Idioma",
      languageHint: "Define o idioma da interface e das análises geradas pela IA.",
      appearance: "Aparência",
      appearanceHint: "Escolha Claro, Escuro ou siga a aparência do macOS.",
      themeSystem: "Sistema",
      themeLight: "Claro",
      themeDark: "Escuro",
      checkForUpdates: "Buscar Atualizações",
      autostartLabel: "Iniciar com o macOS",
      autostartHint: "Abre o Macleaner na barra de menus ao iniciar a sessão.",
      lowDiskAlertShort: "Alerta de disco (<15%)",
      lowDiskAlertHint: "Envia uma notificação nativa quando o volume ficar abaixo de 15% livres.",
      devToolsSection: "Ferramentas Dev",
      generalSection: "Geral",
      advancedSection: "Avançado",
      devModeLabel: "Modo Desenvolvedor",
      devModeHint: "Ativa limpeza avançada para Projetos, Xcode, Docker e Homebrew.",
      openDevTools: "Abrir Ferramentas Dev",
      devToolsSubLabel: "Projetos · Xcode · Docker · Ferram.",
      backToSettings: "Ajustes",
      aiAccordionTitle: "Classificação por IA",
      aiStatusOllama: (model) => `Ollama · ${model}`,
      aiStatusExternal: "API Externa",
      aiStatusOff: "Desativada",
      ignoredAccordionTitle: "Pastas Ignoradas",
      allowlistEmpty: "Nenhuma pasta ignorada. Use \"Ignorar sempre\" em Itens para pular pastas no scan.",
      allowlistHint: "Essas pastas são puladas no scan e na IA. Remova para analisar novamente.",
      allowlistRestore: "Remover",
      minFolderSize: "Tamanho mínimo de pasta",
      minFolderSizeShort: "Tamanho mín.",
      minSizeAria: "Tamanho mínimo em megabytes",
      aiEngineLabel: "Motor de IA (executado apenas no scan)",
      providerOllama: "IA Local (Ollama)",
      providerExternal: "API Externa (HTTPS)",
      providerDisabled: "Desativada (Apenas regras)",
      ollamaEndpoint: "Endpoint do Ollama",
      localModel: "Modelo local",
      autoModel: "Auto (detectar modelo instalado)",
      ollamaHint: "Analisa subpastas reais durante o scan e libera a RAM ao terminar.",
      externalEndpoint: "Endpoint OpenAI-compatible (HTTPS)",
      model: "Modelo",
      apiKey: "Chave da API",
      disabledHint: "Pastas fora das regras locais permanecem marcadas como Alto risco.",
      detectModels: "Detectar Modelos",
      detecting: "Detectando…",
      saveSettings: "Salvar Ajustes",
      saving: "Salvando…",
      scanProfileLabel: "Perfil de scan",
      scanProfileHint: "Rápido varre caches e alvos principais; Completo analisa pastas mais profundas da Library.",
      scanProfileAria: "Perfil de scan",
      profileFast: "Rápido",
      profileFull: "Completo",
      rulesLogsAccordionTitle: "Regras e Diagnósticos",
      rulesBadgeCount: (count) => (count === 1 ? "1 regra" : `${count} regras`),
      rulesBadgeError: "Erro",
      customRulesTitle: "Regras Custom",
      customRulesCount: (count) =>
        count === 0
          ? "Nenhuma regra custom carregada"
          : count === 1
            ? "1 regra custom ativa"
            : `${count} regras custom ativas`,
      customRulesOpen: "Abrir",
      customRulesReload: "Recarregar",
      customRulesReloading: "…",
      diagnosticLogsTitle: "Logs de Diagnóstico",
      diagnosticLogsHint: "Logs rotacionados · Zero telemetria",
      openLogs: "Abrir Logs",
    },
    toasts: {
      diskError: (err) => `Erro ao ler disco: ${err}`,
      scanComplete: (size) => `Scan concluído: ${size} encontrados`,
      scanFailed: (err) => `Falha no scan: ${err}`,
      trashNoneMoved: (reason) => `Não foi possível mover: ${reason}`,
      trashPartial: (moved, failed) => `${moved} movidos para a Lixeira (${failed} falharam)`,
      trashMoved: (size) => `${size} movidos para a Lixeira`,
      trashError: (err) => `Erro ao mover para Lixeira: ${err}`,
      revealError: (err) => `Não foi possível abrir no Finder: ${err}`,
      pathIgnored: (name) => `"${name}" adicionada às pastas ignoradas`,
      pathUnignored: (name) => `"${name}" removida das pastas ignoradas — reescaneie para analisar`,
      ignoreError: (err) => `Erro ao atualizar pastas ignoradas: ${err}`,
      autostartError: (err) => `Erro ao configurar início automático: ${err}`,
      snapshotsLoadError: (err) => `Erro ao listar snapshots APFS: ${err}`,
      snapshotsDeleted: (count) =>
        count === 1 ? "1 snapshot APFS removido" : `${count} snapshots APFS removidos`,
      snapshotsPartial: (deleted, failed) =>
        `${deleted} snapshots removidos (${failed} falharam)`,
      snapshotsCancelled: "Remoção de snapshot cancelada",
      snapshotsError: (err) => `Erro ao remover snapshot APFS: ${err}`,
      updateError: (err) => `Erro ao atualizar: ${err}`,
      updateInstalling: "Baixando e instalando atualização…",
      updateRestarting: "Atualização pronta. Reiniciando Macleaner…",
      updateAvailable: (latest, current) => `Nova versão v${latest} disponível (atual: v${current})`,
      updateLatest: (version) => `Você já está na versão mais recente (v${version})`,
      settingsSaved: "Ajustes salvos",
      settingsSaveError: (err) => `Falha ao salvar ajustes: ${err}`,
      modelsDetected: (list) => `Modelos detectados: ${list}`,
      noModelsFound: "Nenhum modelo encontrado no Ollama",
      rulesOpened: "user_rules.toml exibido no Finder.",
      rulesReloaded: (count) =>
        count === 1 ? "1 regra custom recarregada" : `${count} regras custom recarregadas`,
      rulesError: (err) => `Erro nas regras custom: ${err}`,
      logsOpenError: (err) => `Não foi possível abrir pasta de logs: ${err}`,
      profileSwitched: (profile) => `Perfil de scan: ${profile}`,
    },
    days: {
      today: "hoje",
      oneDay: "há 1 dia",
      nDays: (n) => `há ${n} dias`,
    },
    dev: {
      subtabs: {
        projects: "Projetos",
        xcode: "Xcode",
        docker: "Docker",
        tools: "Ferram.",
      },
      refreshAria: "Atualizar seção Dev",
      loadError: (err) => `Erro ao inspecionar: ${err}`,
      cleanAction: "Limpar",
      cleaningAction: "Limpando…",
      deleteAction: "Remover",
      deletingAction: "Removendo…",
      runAction: "Executar",
      runningAction: "Executando…",
      projects: {
        rootsTitle: "Pastas Dev",
        addFolder: "Pasta",
        scan: "Escanear",
        scanning: "Escaneando…",
        removeRootAria: (name) => `Remover pasta ${name}`,
        noRootsHint: "Adicione uma pasta de código (ex.: ~/Projects) para encontrar node_modules, target e .venv.",
        noRootsTitle: "Nenhuma pasta configurada",
        noRootsDesc: "Adicione suas pastas de projetos para detectar artefatos de build recuperáveis.",
        filterAll: "Todos",
        filter30: ">30d",
        filter90: ">90d",
        cleanOlder: (days) => `Limpar >${days}d`,
        emptyTitle: "Nenhum artefato encontrado",
        emptyDesc: "Nenhum artefato pesado (node_modules, target, .venv, build) detectado nas pastas monitoradas.",
        filterEmptyTitle: "Nenhum projeto neste filtro",
        filterEmptyDesc: "Tente outro período de inatividade ou reescaneie suas pastas.",
        summaryLine: (count, size) => `${count} projetos · ${size}`,
        inactiveShort: (days) => (days === 0 ? "hoje" : `${days}d`),
        confirmTrashArtifact: (artifact, project, size) =>
          `Mover "${artifact}" de ${project} (${size}) para a Lixeira?`,
        confirmTrashBulk: (count, size, days) =>
          `Mover ${count} artefatos de projetos inativos há >${days}d (${size}) para a Lixeira?`,
        rootAdded: (name) => `Pasta "${name}" adicionada`,
        rootRemoved: (name) => `Pasta "${name}" removida`,
        rootError: (err) => `Erro ao gerenciar pastas: ${err}`,
        scanError: (err) => `Falha ao escanear projetos: ${err}`,
      },
      xcode: {
        notInstalledTitle: "Xcode não detectado",
        notInstalledDesc: "Nenhum dado do Xcode ou simuladores foi encontrado neste Mac.",
        summaryTitle: "Xcode & Simuladores",
        allCleanTitle: "Xcode limpo",
        allCleanDesc: "Nenhum cache pesado, simulador indisponível ou runtime encontrado.",
        unavailableTitle: "Simuladores indisponíveis",
        unavailableDesc: "Dispositivos órfãos de versões antigas do Xcode.",
        cleanUnavailable: "Limpar indisponíveis",
        runtimesTitle: "Runtimes de Simulador",
        areasTitle: "Áreas do Xcode",
        categoryLabels: {
          derived_data: "DerivedData",
          archives: "Arquivos",
          device_support: "DeviceSupport",
          simulator_caches: "Caches",
          previews: "Previews",
        },
        moreCount: (n) => `+${n} mais`,
        confirmUnavailable: (count, size) =>
          `Remover ${count} simuladores indisponíveis (${size}) via simctl?`,
        confirmRuntime: (name, size) =>
          `Remover runtime "${name}" (${size}) via simctl?`,
        confirmTrashArea: (name, size) =>
          `Mover "${name}" (${size}) para a Lixeira?`,
        unavailableCleaned: (count, size) =>
          `${count} simuladores removidos (${size})`,
        runtimeDeleted: (name, size) =>
          `Runtime "${name}" removido (${size})`,
        actionError: (err) => `Erro no Xcode: ${err}`,
      },
      docker: {
        notInstalledTitle: "Docker / OrbStack não detectado",
        notInstalledDesc: "Instale o Docker Desktop ou OrbStack para inspecionar imagens, containers e caches.",
        stoppedTitle: "Daemon parado",
        stoppedDesc: (engine) => `Inicie o ${engine} para inspecionar e limpar recursos de container.`,
        retry: "Tentar novamente",
        footprintLabel: "Uso em disco",
        reclaimableLabel: "Recuperável",
        resourcesTitle: "Recursos",
        activeOfTotal: (active, total) => `${active} ativos de ${total}`,
        reclaimablePct: (size, pct) => `${size} (${pct}%)`,
        clean: "Limpar",
        cleanStatus: "Limpo",
        readOnlyBadge: "Somente leitura",
        volumesSafetyNote: "Volumes podem conter bancos de dados e nunca são limpos automaticamente.",
        kindLabels: {
          "build-cache": "Build Cache",
          images: "Imagens",
          containers: "Containers",
          volumes: "Volumes Locais",
        },
        confirmPrune: (kindLabel, size) =>
          `Executar prune permanente em ${kindLabel} (~${size} recuperáveis)?`,
        pruneSuccess: (size) => `Docker limpo: ${size} liberados`,
        pruneError: (err) => `Erro ao limpar Docker: ${err}`,
      },
      tools: {
        brewTitle: "Homebrew",
        dryRunBadge: "Dry-run",
        brewNotInstalled: "Homebrew não detectado neste Mac.",
        brewClean: "Homebrew já está limpo — nenhum pacote obsoleto encontrado.",
        brewOutdatedSummary: (count, size) => `${count} itens antigos · ~${size} recuperáveis`,
        showPreview: (count) => `Prévia (${count})`,
        hidePreview: "Ocultar prévia",
        runCleanup: "Executar brew cleanup",
        autoremoveTitle: (count) => `${count} dependências órfãs (autoremove)`,
        runAutoremove: "Executar brew autoremove",
        cachesTitle: "Caches de Toolchains",
        cachesEmpty: "Nenhum cache pesado de toolchain detectado.",
        confirmBrewCleanup: (size) =>
          `Executar "brew cleanup" permanentemente (~${size} recuperáveis)?`,
        confirmBrewAutoremove: (count) =>
          `Executar "brew autoremove" para remover ${count} dependências órfãs?`,
        confirmTrashCache: (name, size) =>
          `Mover cache "${name}" (${size}) para a Lixeira?`,
        brewSuccess: (action, size) =>
          `${action} concluído (${size})`,
        brewError: (err) => `Erro no Homebrew: ${err}`,
        cacheTrashed: (name, size) =>
          `"${name}" (${size}) movido para a Lixeira`,
      },
    },
    uninstaller: {
      title: "Desinstalador de Apps",
      refreshAria: "Atualizar apps instalados",
      loading: "Mapeando apps instalados e sobras…",
      loadError: (err) => `Erro ao listar apps: ${err}`,
      retry: "Tentar novamente",
      searchPlaceholder: "Buscar apps…",
      searchAria: "Buscar apps instalados",
      clearSearchAria: "Limpar busca",
      sortAria: "Ordenar apps",
      sortLargest: "Maiores",
      sortName: "Nome",
      summaryLine: (count, size) =>
        count === 1 ? `1 app · ${size}` : `${formatInt(count, "pt-br")} apps · ${size}`,
      emptyTitle: "Nenhum app encontrado",
      emptyDesc: "Nenhum app removível encontrado em /Applications ou ~/Applications.",
      searchEmptyTitle: "Nenhum app correspondente",
      searchEmptyDesc: "Tente outro nome de app ou bundle ID.",
      resetSearch: "Limpar busca",
      runningBadge: "Em execução",
      runningTooltip: "Encerre este app antes de desinstalar para uma remoção limpa",
      calculatingSize: "Calculando…",
      leftoversSummary: (count, size) =>
        count === 1 ? `1 sobra · ${size}` : `${count} sobras · ${size}`,
      leftoversCountOnly: (count) => (count === 1 ? "1 sobra" : `${count} sobras`),
      appOnly: "Apenas o app",
      appBundleBadge: "App",
      appBundleLockedAria: "Pacote do aplicativo (sempre incluído)",
      leftoverToggleAria: (name) => `Incluir ${name}`,
      expandAppAria: (name, expanded) => (expanded ? `Recolher ${name}` : `Inspecionar ${name}`),
      noLeftoversFound: "Nenhuma sobra em ~/Library encontrada para este app.",
      moveToTrashWithSize: (size) => `Mover para Lixeira (${size})`,
      confirmUninstall: (name, leftoverCount, size, isRunning) => {
        const base =
          leftoverCount > 0
            ? `Mover "${name}" e ${leftoverCount} ${leftoverCount === 1 ? "sobra" : "sobras"} (${size}) para a Lixeira?`
            : `Mover "${name}" (${size}) para a Lixeira?`;
        return isRunning ? `${base} Atenção: o app está em execução — encerre-o antes.` : base;
      },
      uninstallSuccess: (name, size) => `"${name}" (${size}) movido para a Lixeira`,
      uninstallPartial: (name, moved, failed) => {
        const movedPart =
          moved === 1 ? "1 item movido para a Lixeira" : `${moved} itens movidos para a Lixeira`;
        const failedPart =
          failed === 1
            ? "1 falhou — pode exigir permissão"
            : `${failed} falharam — pode exigir permissão`;
        return `"${name}": ${movedPart} (${failedPart})`;
      },
      uninstallAppFailed: (name, reason) => `Não foi possível mover "${name}": ${reason}`,
      uninstallAppFailedWithLeftovers: (name, reason, moved) =>
        `Não foi possível mover "${name}": ${reason} (${moved === 1 ? "1 sobra movida" : `${moved} sobras movidas`})`,
      uninstallUnknownFailure:
        "Não foi possível mover o aplicativo para a Lixeira (pode exigir permissão de administrador).",
      uninstallError: (err) => `Erro ao desinstalar: ${err}`,
      dismissErrorAria: "Dispensar erro",
      kindLabels: {
        app_support: "App Support",
        caches: "Cache",
        preferences: "Preferências",
        containers: "Containers",
        group_containers: "Grupos",
        logs: "Logs",
        saved_state: "Estado Salvo",
        launch_agents: "LaunchAgents",
        http_storages: "HTTP Storage",
        webkit: "WebKit",
      },
    },
  },
  en: {
    htmlLang: "en",
    locale: "en-US",
    tabs: {
      resumo: "Summary",
      itens: "Items",
      dev: "Developer Tools",
      ajustes: "Settings",
      navLabel: "Main navigation",
    },
    confirm: {
      permanentWarning: "Permanent action — does not go to Trash",
    },
    header: {
      updateIdle: "Update",
      checkingUpdate: "Checking…",
      installingUpdate: "Updating…",
      downloadingPct: (pct) => `Downloading ${pct}%…`,
      installVersion: (ver) => `Install v${ver}`,
      checkUpdateTitle: "Check for updates",
      rescanAria: "Scan disk again",
    },
    disk: {
      localFallback: "Local Disk",
      readingVolume: "Reading volume…",
      healthy: "Healthy",
      warn: "Warning",
      critical: "Critical",
      freeOf: (free, total) => `${free} free of ${total}`,
      availableOf: (total) => `available of ${total}`,
      usedPct: (pct) => `${pct}% used`,
      inUse: "Used",
      purgeable: "Purgeable",
      free: "Free",
      fdaBannerText: "Full Disk Access off — some caches hidden",
      fdaBannerTooltip:
        "Grant Full Disk Access in System Settings so Macleaner can scan protected caches like Mail and Safari.",
      fdaGrantAction: "Grant Access",
      fdaDismissAria: "Dismiss Full Disk Access notice",
      fdaOpenError: (err) => `Could not open Full Disk Access settings: ${err}`,
    },
    summary: {
      smartCleanup: "Smart Cleanup",
      readyToScan: "Ready to scan",
      foldersAnalyzed: (count) => `${count} heavy folders analyzed`,
      idleHint: "Scans caches, Xcode, browsers, and subfolders with safe Trash removal.",
      scanDisk: "Scan Disk",
      rescan: "Scan Again",
      scanning: "Scanning…",
      startingScan: "Starting scan…",
      scanningPath: (path) => `Scanning ${path}…`,
      aiRefining: (count) =>
        count === 1 ? "AI refining 1 item…" : `AI refining ${count} items…`,
      cleanSafeCount: (count) => `Clean Safe (${count})`,
      safeLabel: (size) => `${size} safe`,
      reclaimableLabel: (size) => `${size} reclaimable`,
      largestCulprits: "Largest Culprits",
      utilities: "Utilities",
      viewAll: "View all",
      uninstallerTitle: "App Uninstaller",
      uninstallerSubtitle: "Uninstall apps + ~/Library leftovers",
      backToSummary: "Summary",
      profileBadgeHint: (profile) => `Scan profile: ${profile} (click to switch)`,
    },
    storage: {
      title: "Storage Breakdown",
      clickToFilter: "Click to filter",
      categories: {
        developer: "Developer",
        orphan: "Uninstalled",
        browser: "Browsers",
        ai: "AI Models",
        apps: "Apps",
        other: "Caches & Logs",
      },
      hardlinksDedup: (count, saved) =>
        `${count} hardlinks deduplicated · ${saved} not double-counted`,
    },
    items: {
      emptyTitle: "No scan yet",
      emptyDesc: "Run a scan to inspect heavy folders and their subfolders.",
      searchPlaceholder: "Search folders…",
      searchAria: "Search folders",
      clearSearchAria: "Clear search",
      sortAria: "Sort items",
      sortLargest: "Largest",
      sortOldest: "Oldest",
      sortSafest: "Safest",
      filterAll: "All",
      filterOrphan: "Uninstalled",
      orphanBadge: "Uninstalled",
      aiChip: "AI",
      clearCategoryFilterAria: "Clear category filter",
      cleanSafe: "Clean Safe",
      filterEmptyTitle: "No items in this filter",
      filterEmptyDesc: "Try another filter, category, or search term.",
      resetFilters: "Reset filters",
      filesCount: (count) => `${count} files`,
      cleanableNote: (size) => ` · ${size} cleanable`,
      subfoldersCount: (count) => `Subfolders (${count})`,
      hide: "Hide",
      revealInFinder: "Reveal in Finder",
      ignoreAlways: "Ignore always",
      trash: "Trash",
      confirmTrashItem: (name, size) => `Move "${name}" (${size}) to Trash?`,
      confirmTrashSafe: (count, size) => `Move ${count} safe items (${size}) to Trash?`,
      cancel: "Cancel",
      moveToTrash: "Move to Trash",
      moving: "Moving…",
    },
    snapshots: {
      title: "APFS Snapshots",
      refreshAria: "Refresh APFS snapshots",
      loading: "Checking local Time Machine snapshots…",
      unsupported: "Local APFS snapshots are only available on macOS.",
      empty: "No local Time Machine snapshots found.",
      summaryLine: (count) =>
        count === 1
          ? "1 local Time Machine snapshot contributing to System Data."
          : `${count} local Time Machine snapshots contributing to System Data.`,
      hint: "Local Time Machine snapshots inflate System Data. Removal is permanent.",
      show: "View",
      hide: "Hide",
      clearAll: "Purge all",
      remove: "Delete",
      removing: "Deleting…",
      confirmSingle: (date) => `Permanently delete APFS snapshot from ${date}?`,
      confirmAll: (count) => `Permanently delete ${count} local APFS snapshots?`,
      confirmAction: "Delete Snapshot",
    },
    risk: {
      baixo: "Low",
      medio: "Medium",
      alto: "High",
    },
    settings: {
      loading: "Loading settings…",
      languageLabel: "Language",
      languageHint: "Sets the interface language and AI analysis summaries.",
      appearance: "Appearance",
      appearanceHint: "Choose Light, Dark, or match your macOS appearance.",
      themeSystem: "System",
      themeLight: "Light",
      themeDark: "Dark",
      checkForUpdates: "Check for Updates",
      autostartLabel: "Launch at login",
      autostartHint: "Opens Macleaner in the menu bar when macOS starts.",
      lowDiskAlertShort: "Low-disk alert (<15%)",
      lowDiskAlertHint: "Sends a native notification when free volume space drops below 15%.",
      devToolsSection: "Developer Tools",
      generalSection: "General",
      advancedSection: "Advanced",
      devModeLabel: "Developer Mode",
      devModeHint: "Enable advanced cleanup tools for Projects, Xcode, Docker, and Homebrew.",
      openDevTools: "Open Developer Tools",
      devToolsSubLabel: "Projects · Xcode · Docker · Tools",
      backToSettings: "Settings",
      aiAccordionTitle: "AI Classification",
      aiStatusOllama: (model) => `Ollama · ${model}`,
      aiStatusExternal: "External API",
      aiStatusOff: "Off",
      ignoredAccordionTitle: "Ignored Folders",
      allowlistEmpty: "No ignored folders yet. Use \"Ignore always\" in Items to skip folders during scans.",
      allowlistHint: "These folders are skipped during scans and AI analysis. Remove one to scan it again.",
      allowlistRestore: "Remove",
      minFolderSize: "Minimum folder size",
      minFolderSizeShort: "Min. size",
      minSizeAria: "Minimum size in megabytes",
      aiEngineLabel: "AI Engine (runs only during scan)",
      providerOllama: "Local AI (Ollama)",
      providerExternal: "External API (HTTPS)",
      providerDisabled: "Disabled (Rules only)",
      ollamaEndpoint: "Ollama endpoint",
      localModel: "Local model",
      autoModel: "Auto (detect installed model)",
      ollamaHint: "Analyzes real subfolders during scan and frees RAM right after.",
      externalEndpoint: "OpenAI-compatible endpoint (HTTPS)",
      model: "Model",
      apiKey: "API key",
      disabledHint: "Unmapped folders remain marked as High risk for safety.",
      detectModels: "Detect Models",
      detecting: "Detecting…",
      saveSettings: "Save Settings",
      saving: "Saving…",
      scanProfileLabel: "Scan profile",
      scanProfileHint: "Fast scans caches & high-impact targets; Full also inspects deeper Library folders.",
      scanProfileAria: "Scan profile",
      profileFast: "Fast",
      profileFull: "Full",
      rulesLogsAccordionTitle: "Rules & Diagnostics",
      rulesBadgeCount: (count) => `${count} custom`,
      rulesBadgeError: "Error",
      customRulesTitle: "Custom Rules",
      customRulesCount: (count) =>
        count === 0
          ? "No custom rules loaded"
          : count === 1
            ? "1 custom rule active"
            : `${count} custom rules active`,
      customRulesOpen: "Open",
      customRulesReload: "Reload",
      customRulesReloading: "…",
      diagnosticLogsTitle: "Diagnostic Logs",
      diagnosticLogsHint: "Local rotated logs · Zero telemetry",
      openLogs: "Open Logs",
    },
    toasts: {
      diskError: (err) => `Disk read error: ${err}`,
      scanComplete: (size) => `Scan finished: ${size} found`,
      scanFailed: (err) => `Scan failed: ${err}`,
      trashNoneMoved: (reason) => `Could not move: ${reason}`,
      trashPartial: (moved, failed) => `${moved} moved to Trash (${failed} failed)`,
      trashMoved: (size) => `${size} moved to Trash`,
      trashError: (err) => `Trash error: ${err}`,
      revealError: (err) => `Could not reveal in Finder: ${err}`,
      pathIgnored: (name) => `"${name}" added to allowlist`,
      pathUnignored: (name) => `"${name}" removed from allowlist — scan again to inspect`,
      ignoreError: (err) => `Failed to update allowlist: ${err}`,
      autostartError: (err) => `Failed to update launch at login: ${err}`,
      snapshotsLoadError: (err) => `Failed to list APFS snapshots: ${err}`,
      snapshotsDeleted: (count) =>
        count === 1 ? "1 APFS snapshot deleted" : `${count} APFS snapshots deleted`,
      snapshotsPartial: (deleted, failed) =>
        `${deleted} snapshots deleted (${failed} failed)`,
      snapshotsCancelled: "Snapshot deletion canceled",
      snapshotsError: (err) => `Snapshot deletion error: ${err}`,
      updateError: (err) => `Update failed: ${err}`,
      updateInstalling: "Downloading and installing update…",
      updateRestarting: "Update ready. Restarting Macleaner…",
      updateAvailable: (latest, current) => `New version v${latest} available (current: v${current})`,
      updateLatest: (version) => `You're on the latest version (v${version})`,
      settingsSaved: "Settings saved",
      settingsSaveError: (err) => `Failed to save settings: ${err}`,
      modelsDetected: (list) => `Detected models: ${list}`,
      noModelsFound: "No models installed in Ollama",
      rulesOpened: "Revealed user_rules.toml in Finder.",
      rulesReloaded: (count) =>
        count === 1 ? "Reloaded 1 custom rule" : `Reloaded ${count} custom rules`,
      rulesError: (err) => `Custom rules error: ${err}`,
      logsOpenError: (err) => `Could not open logs folder: ${err}`,
      profileSwitched: (profile) => `Scan profile: ${profile}`,
    },
    days: {
      today: "today",
      oneDay: "1 day ago",
      nDays: (n) => `${n} days ago`,
    },
    dev: {
      subtabs: {
        projects: "Projects",
        xcode: "Xcode",
        docker: "Docker",
        tools: "Tools",
      },
      refreshAria: "Refresh Dev section",
      loadError: (err) => `Inspection error: ${err}`,
      cleanAction: "Clean",
      cleaningAction: "Cleaning…",
      deleteAction: "Delete",
      deletingAction: "Deleting…",
      runAction: "Run",
      runningAction: "Running…",
      projects: {
        rootsTitle: "Dev folders",
        addFolder: "Folder",
        scan: "Scan",
        scanning: "Scanning…",
        removeRootAria: (name) => `Remove folder ${name}`,
        noRootsHint: "Add a code folder (e.g. ~/Projects) to locate node_modules, target, and .venv.",
        noRootsTitle: "No folders configured",
        noRootsDesc: "Add your project folders to discover reclaimable build artifacts.",
        filterAll: "All",
        filter30: ">30d",
        filter90: ">90d",
        cleanOlder: (days) => `Clean >${days}d`,
        emptyTitle: "No artifacts found",
        emptyDesc: "No heavy build artifacts (node_modules, target, .venv, build) found in watched folders.",
        filterEmptyTitle: "No projects in this filter",
        filterEmptyDesc: "Pick another inactivity window or rescan your folders.",
        summaryLine: (count, size) => `${count} projects · ${size}`,
        inactiveShort: (days) => (days === 0 ? "today" : `${days}d`),
        confirmTrashArtifact: (artifact, project, size) =>
          `Move "${artifact}" from ${project} (${size}) to Trash?`,
        confirmTrashBulk: (count, size, days) =>
          `Move ${count} artifacts from projects inactive >${days}d (${size}) to Trash?`,
        rootAdded: (name) => `Folder "${name}" added`,
        rootRemoved: (name) => `Folder "${name}" removed`,
        rootError: (err) => `Folder update failed: ${err}`,
        scanError: (err) => `Project scan failed: ${err}`,
      },
      xcode: {
        notInstalledTitle: "Xcode not detected",
        notInstalledDesc: "No Xcode data or simulators were found on this Mac.",
        summaryTitle: "Xcode & Simulators",
        allCleanTitle: "Xcode is clean",
        allCleanDesc: "No heavy caches, unavailable simulators, or runtimes found.",
        unavailableTitle: "Unavailable simulators",
        unavailableDesc: "Orphaned simulator devices from older Xcode releases.",
        cleanUnavailable: "Clean unavailable",
        runtimesTitle: "Simulator Runtimes",
        areasTitle: "Xcode Areas",
        categoryLabels: {
          derived_data: "DerivedData",
          archives: "Archives",
          device_support: "DeviceSupport",
          simulator_caches: "Caches",
          previews: "Previews",
        },
        moreCount: (n) => `+${n} more`,
        confirmUnavailable: (count, size) =>
          `Delete ${count} unavailable simulators (${size}) via simctl?`,
        confirmRuntime: (name, size) =>
          `Delete runtime "${name}" (${size}) via simctl?`,
        confirmTrashArea: (name, size) =>
          `Move "${name}" (${size}) to Trash?`,
        unavailableCleaned: (count, size) =>
          `${count} simulators deleted (${size})`,
        runtimeDeleted: (name, size) =>
          `Runtime "${name}" deleted (${size})`,
        actionError: (err) => `Xcode error: ${err}`,
      },
      docker: {
        notInstalledTitle: "Docker / OrbStack not detected",
        notInstalledDesc: "Install Docker Desktop or OrbStack to inspect images, containers, and caches.",
        stoppedTitle: "Daemon stopped",
        stoppedDesc: (engine) => `Start ${engine} to inspect and prune container resources.`,
        retry: "Retry",
        footprintLabel: "Disk footprint",
        reclaimableLabel: "Reclaimable",
        resourcesTitle: "Resources",
        activeOfTotal: (active, total) => `${active} active of ${total}`,
        reclaimablePct: (size, pct) => `${size} (${pct}%)`,
        clean: "Prune",
        cleanStatus: "Clean",
        readOnlyBadge: "Read-only",
        volumesSafetyNote: "Volumes may hold databases and are never pruned automatically.",
        kindLabels: {
          "build-cache": "Build Cache",
          images: "Images",
          containers: "Containers",
          volumes: "Local Volumes",
        },
        confirmPrune: (kindLabel, size) =>
          `Permanently prune ${kindLabel} (~${size} reclaimable)?`,
        pruneSuccess: (size) => `Docker pruned: ${size} freed`,
        pruneError: (err) => `Docker prune error: ${err}`,
      },
      tools: {
        brewTitle: "Homebrew",
        dryRunBadge: "Dry-run",
        brewNotInstalled: "Homebrew was not detected on this Mac.",
        brewClean: "Homebrew is already clean — no outdated items found.",
        brewOutdatedSummary: (count, size) => `${count} outdated items · ~${size} reclaimable`,
        showPreview: (count) => `Preview (${count})`,
        hidePreview: "Hide preview",
        runCleanup: "Run brew cleanup",
        autoremoveTitle: (count) => `${count} unused dependencies (autoremove)`,
        runAutoremove: "Run brew autoremove",
        cachesTitle: "Toolchain Caches",
        cachesEmpty: "No heavy toolchain caches detected.",
        confirmBrewCleanup: (size) =>
          `Run "brew cleanup" permanently (~${size} reclaimable)?`,
        confirmBrewAutoremove: (count) =>
          `Run "brew autoremove" to uninstall ${count} unused dependencies?`,
        confirmTrashCache: (name, size) =>
          `Move "${name}" cache (${size}) to Trash?`,
        brewSuccess: (action, size) =>
          `${action} completed (${size})`,
        brewError: (err) => `Homebrew error: ${err}`,
        cacheTrashed: (name, size) =>
          `"${name}" (${size}) moved to Trash`,
      },
    },
    uninstaller: {
      title: "App Uninstaller",
      refreshAria: "Refresh installed apps",
      loading: "Scanning installed apps & leftovers…",
      loadError: (err) => `Failed to list apps: ${err}`,
      retry: "Retry",
      searchPlaceholder: "Search apps…",
      searchAria: "Search installed apps",
      clearSearchAria: "Clear search",
      sortAria: "Sort apps",
      sortLargest: "Largest",
      sortName: "Name",
      summaryLine: (count, size) =>
        count === 1 ? `1 app · ${size}` : `${formatInt(count, "en")} apps · ${size}`,
      emptyTitle: "No apps found",
      emptyDesc: "No removable apps were found in /Applications or ~/Applications.",
      searchEmptyTitle: "No matching apps",
      searchEmptyDesc: "Try another app name or bundle ID.",
      resetSearch: "Clear search",
      runningBadge: "Running",
      runningTooltip: "Quit this app before uninstalling for a clean removal",
      calculatingSize: "Calculating…",
      leftoversSummary: (count, size) =>
        count === 1 ? `1 leftover · ${size}` : `${count} leftovers · ${size}`,
      leftoversCountOnly: (count) => (count === 1 ? "1 leftover" : `${count} leftovers`),
      appOnly: "App only",
      appBundleBadge: "App",
      appBundleLockedAria: "Application bundle (always included)",
      leftoverToggleAria: (name) => `Include ${name}`,
      expandAppAria: (name, expanded) => (expanded ? `Collapse ${name}` : `Inspect ${name}`),
      noLeftoversFound: "No ~/Library leftovers traced for this app.",
      moveToTrashWithSize: (size) => `Move to Trash (${size})`,
      confirmUninstall: (name, leftoverCount, size, isRunning) => {
        const base =
          leftoverCount > 0
            ? `Move "${name}" and ${leftoverCount} leftover${leftoverCount === 1 ? "" : "s"} (${size}) to Trash?`
            : `Move "${name}" (${size}) to Trash?`;
        return isRunning ? `${base} Warning: this app is running — quit it first.` : base;
      },
      uninstallSuccess: (name, size) => `"${name}" (${size}) moved to Trash`,
      uninstallPartial: (name, moved, failed) => {
        const movedPart =
          moved === 1 ? "1 item moved to Trash" : `${moved} items moved to Trash`;
        return `"${name}": ${movedPart} (${failed} failed — may need admin permission)`;
      },
      uninstallAppFailed: (name, reason) => `Could not trash "${name}": ${reason}`,
      uninstallAppFailedWithLeftovers: (name, reason, moved) =>
        `Could not trash "${name}": ${reason} (${moved === 1 ? "1 leftover moved" : `${moved} leftovers moved`})`,
      uninstallUnknownFailure:
        "Could not move application bundle to Trash (may require admin permission).",
      uninstallError: (err) => `Uninstall error: ${err}`,
      dismissErrorAria: "Dismiss error",
      kindLabels: {
        app_support: "App Support",
        caches: "Cache",
        preferences: "Preferences",
        containers: "Containers",
        group_containers: "Groups",
        logs: "Logs",
        saved_state: "Saved State",
        launch_agents: "LaunchAgents",
        http_storages: "HTTP Storage",
        webkit: "WebKit",
      },
    },
  },
  es: {
    htmlLang: "es",
    locale: "es-ES",
    tabs: {
      resumo: "Resumen",
      itens: "Ítems",
      dev: "Herramientas Dev",
      ajustes: "Ajustes",
      navLabel: "Navegación principal",
    },
    confirm: {
      permanentWarning: "Acción permanente — no va a la Papelera",
    },
    header: {
      updateIdle: "Actualizar",
      checkingUpdate: "Buscando…",
      installingUpdate: "Actualizando…",
      downloadingPct: (pct) => `Bajando ${pct}%…`,
      installVersion: (ver) => `Instalar v${ver}`,
      checkUpdateTitle: "Buscar actualizaciones",
      rescanAria: "Escanear disco de nuevo",
    },
    disk: {
      localFallback: "Disco Local",
      readingVolume: "Leyendo volumen…",
      healthy: "Saludable",
      warn: "Atención",
      critical: "Crítico",
      freeOf: (free, total) => `${free} libres de ${total}`,
      availableOf: (total) => `disponibles de ${total}`,
      usedPct: (pct) => `${pct}% usado`,
      inUse: "En uso",
      purgeable: "Purgable",
      free: "Libre",
      fdaBannerText: "Sin Acceso Total al Disco — cachés ocultos",
      fdaBannerTooltip:
        "Concede Acceso Total al Disco en Ajustes del Sistema para analizar cachés protegidos como Mail y Safari.",
      fdaGrantAction: "Permitir",
      fdaDismissAria: "Descartar aviso de Acceso Total al Disco",
      fdaOpenError: (err) => `No se pudieron abrir los ajustes de Acceso Total al Disco: ${err}`,
    },
    summary: {
      smartCleanup: "Limpieza Inteligente",
      readyToScan: "Listo para escanear",
      foldersAnalyzed: (count) => `${count} carpetas pesadas analizadas`,
      idleHint: "Analiza cachés, Xcode, navegadores y subcarpetas con envío seguro a la Papelera.",
      scanDisk: "Escanear Disco",
      rescan: "Reescanear",
      scanning: "Escaneando…",
      startingScan: "Iniciando escaneo…",
      scanningPath: (path) => `Escaneando ${path}…`,
      aiRefining: (count) =>
        count === 1 ? "IA refinando 1 ítem…" : `IA refinando ${count} ítems…`,
      cleanSafeCount: (count) => `Limpiar Seguros (${count})`,
      safeLabel: (size) => `${size} seguros`,
      reclaimableLabel: (size) => `${size} recuperables`,
      largestCulprits: "Mayores Ocupantes",
      utilities: "Utilidades",
      viewAll: "Ver todos",
      uninstallerTitle: "Desinstalador de Apps",
      uninstallerSubtitle: "Desinstala apps + restos en ~/Library",
      backToSummary: "Resumen",
      profileBadgeHint: (profile) => `Perfil de escaneo: ${profile} (clic para cambiar)`,
    },
    storage: {
      title: "Desglose de Espacio",
      clickToFilter: "Clic para filtrar",
      categories: {
        developer: "Desarrollo",
        orphan: "Desinstaladas",
        browser: "Navegadores",
        ai: "Modelos IA",
        apps: "Apps",
        other: "Cachés y Logs",
      },
      hardlinksDedup: (count, saved) =>
        `${count} enlaces duros deduplicados · ${saved} sin doble conteo`,
    },
    items: {
      emptyTitle: "Sin escaneo aún",
      emptyDesc: "Ejecuta un escaneo para listar las carpetas pesadas y subcarpetas.",
      searchPlaceholder: "Buscar carpetas…",
      searchAria: "Buscar carpetas",
      clearSearchAria: "Limpiar búsqueda",
      sortAria: "Ordenar ítems",
      sortLargest: "Más grandes",
      sortOldest: "Más antiguos",
      sortSafest: "Más seguros",
      filterAll: "Todos",
      filterOrphan: "Desinstaladas",
      orphanBadge: "Desinstalada",
      aiChip: "IA",
      clearCategoryFilterAria: "Quitar filtro de categoría",
      cleanSafe: "Limpiar Seguros",
      filterEmptyTitle: "Sin elementos en este filtro",
      filterEmptyDesc: "Prueba otro filtro, categoría o término de búsqueda.",
      resetFilters: "Restablecer filtros",
      filesCount: (count) => `${count} arch`,
      cleanableNote: (size) => ` · ${size} limpiables`,
      subfoldersCount: (count) => `Subcarpetas (${count})`,
      hide: "Ocultar",
      revealInFinder: "Mostrar en Finder",
      ignoreAlways: "Ignorar siempre",
      trash: "Papelera",
      confirmTrashItem: (name, size) => `¿Mover "${name}" (${size}) a la Papelera?`,
      confirmTrashSafe: (count, size) => `¿Mover ${count} elementos seguros (${size}) a la Papelera?`,
      cancel: "Cancelar",
      moveToTrash: "Mover a la Papelera",
      moving: "Moviendo…",
    },
    snapshots: {
      title: "Snapshots APFS",
      refreshAria: "Actualizar snapshots APFS",
      loading: "Comprobando snapshots locales de Time Machine…",
      unsupported: "Los snapshots APFS locales solo están disponibles en macOS.",
      empty: "No se encontraron snapshots locales de Time Machine.",
      summaryLine: (count) =>
        count === 1
          ? "1 snapshot local de Time Machine ocupando Datos del Sistema."
          : `${count} snapshots locales de Time Machine ocupando Datos del Sistema.`,
      hint: "Los snapshots locales inflan Datos del Sistema. Su eliminación es permanente.",
      show: "Ver",
      hide: "Ocultar",
      clearAll: "Limpiar todos",
      remove: "Eliminar",
      removing: "Eliminando…",
      confirmSingle: (date) => `¿Eliminar permanentemente el snapshot APFS de ${date}?`,
      confirmAll: (count) => `¿Eliminar permanentemente ${count} snapshots APFS locales?`,
      confirmAction: "Eliminar Snapshot",
    },
    risk: {
      baixo: "Bajo",
      medio: "Medio",
      alto: "Alto",
    },
    settings: {
      loading: "Cargando ajustes…",
      languageLabel: "Idioma",
      languageHint: "Define el idioma de la interfaz y del análisis de IA.",
      appearance: "Apariencia",
      appearanceHint: "Elige Claro, Oscuro o sigue la apariencia de macOS.",
      themeSystem: "Sistema",
      themeLight: "Claro",
      themeDark: "Oscuro",
      checkForUpdates: "Buscar Actualizaciones",
      autostartLabel: "Iniciar con macOS",
      autostartHint: "Abre Macleaner en la barra de menú al iniciar sesión.",
      lowDiskAlertShort: "Alerta de disco (<15%)",
      lowDiskAlertHint: "Envía una notificación nativa cuando el volumen cae del 15% libre.",
      devToolsSection: "Herramientas Dev",
      generalSection: "General",
      advancedSection: "Avanzado",
      devModeLabel: "Modo Desarrollador",
      devModeHint: "Activa limpieza avanzada para Proyectos, Xcode, Docker y Homebrew.",
      openDevTools: "Abrir Herramientas Dev",
      devToolsSubLabel: "Proyectos · Xcode · Docker · Herram.",
      backToSettings: "Ajustes",
      aiAccordionTitle: "Clasificación por IA",
      aiStatusOllama: (model) => `Ollama · ${model}`,
      aiStatusExternal: "API Externa",
      aiStatusOff: "Desactivada",
      ignoredAccordionTitle: "Carpetas Ignoradas",
      allowlistEmpty: "Ninguna carpeta ignorada. Usa \"Ignorar siempre\" en Ítems para omitir carpetas en el escaneo.",
      allowlistHint: "Estas carpetas se omiten en el escaneo y en la IA. Quita una para volver a analizarla.",
      allowlistRestore: "Quitar",
      minFolderSize: "Tamaño mínimo de carpeta",
      minFolderSizeShort: "Tamaño mín.",
      minSizeAria: "Tamaño mínimo en megabytes",
      aiEngineLabel: "Motor de IA (solo durante el escaneo)",
      providerOllama: "IA Local (Ollama)",
      providerExternal: "API Externa (HTTPS)",
      providerDisabled: "Desactivada (Solo reglas)",
      ollamaEndpoint: "Endpoint de Ollama",
      localModel: "Modelo local",
      autoModel: "Auto (detectar modelo instalado)",
      ollamaHint: "Analiza subcarpetas reales durante el escaneo y libera la RAM al finalizar.",
      externalEndpoint: "Endpoint OpenAI-compatible (HTTPS)",
      model: "Modelo",
      apiKey: "Clave de API",
      disabledHint: "Las carpetas sin regla conocida permanecen marcadas como riesgo Alto.",
      detectModels: "Detectar Modelos",
      detecting: "Detectando…",
      saveSettings: "Guardar Ajustes",
      saving: "Guardando…",
      scanProfileLabel: "Perfil de escaneo",
      scanProfileHint: "Rápido analiza cachés y objetivos clave; Completo inspecciona carpetas más profundas de Library.",
      scanProfileAria: "Perfil de escaneo",
      profileFast: "Rápido",
      profileFull: "Completo",
      rulesLogsAccordionTitle: "Reglas y Diagnósticos",
      rulesBadgeCount: (count) => (count === 1 ? "1 regla" : `${count} reglas`),
      rulesBadgeError: "Error",
      customRulesTitle: "Reglas Personalizadas",
      customRulesCount: (count) =>
        count === 0
          ? "Sin reglas personalizadas cargadas"
          : count === 1
            ? "1 regla personalizada activa"
            : `${count} reglas personalizadas activas`,
      customRulesOpen: "Abrir",
      customRulesReload: "Recargar",
      customRulesReloading: "…",
      diagnosticLogsTitle: "Logs de Diagnóstico",
      diagnosticLogsHint: "Logs locales rotados · Cero telemetría",
      openLogs: "Abrir Logs",
    },
    toasts: {
      diskError: (err) => `Error al leer disco: ${err}`,
      scanComplete: (size) => `Escaneo completado: ${size} encontrados`,
      scanFailed: (err) => `Fallo en el escaneo: ${err}`,
      trashNoneMoved: (reason) => `No se pudo mover: ${reason}`,
      trashPartial: (moved, failed) => `${moved} movidos a la Papelera (${failed} fallaron)`,
      trashMoved: (size) => `${size} movidos a la Papelera`,
      trashError: (err) => `Error al mover a la Papelera: ${err}`,
      revealError: (err) => `No se pudo abrir en Finder: ${err}`,
      pathIgnored: (name) => `"${name}" añadida a la lista de ignorados`,
      pathUnignored: (name) => `"${name}" quitada de ignorados — escanea de nuevo para verla`,
      ignoreError: (err) => `Error al actualizar ignorados: ${err}`,
      autostartError: (err) => `Error al configurar inicio automático: ${err}`,
      snapshotsLoadError: (err) => `Error al listar snapshots APFS: ${err}`,
      snapshotsDeleted: (count) =>
        count === 1 ? "1 snapshot APFS eliminado" : `${count} snapshots APFS eliminados`,
      snapshotsPartial: (deleted, failed) =>
        `${deleted} snapshots eliminados (${failed} fallaron)`,
      snapshotsCancelled: "Eliminación de snapshot cancelada",
      snapshotsError: (err) => `Error al eliminar snapshot APFS: ${err}`,
      updateError: (err) => `Error al actualizar: ${err}`,
      updateInstalling: "Descargando e instalando actualización…",
      updateRestarting: "Actualización lista. Reiniciando Macleaner…",
      updateAvailable: (latest, current) => `Nueva versión v${latest} disponible (actual: v${current})`,
      updateLatest: (version) => `Ya tienes la versión más reciente (v${version})`,
      settingsSaved: "Ajustes guardados",
      settingsSaveError: (err) => `Error al guardar ajustes: ${err}`,
      modelsDetected: (list) => `Modelos detectados: ${list}`,
      noModelsFound: "No se encontraron modelos en Ollama",
      rulesOpened: "user_rules.toml mostrado en Finder.",
      rulesReloaded: (count) =>
        count === 1 ? "1 regla personalizada recargada" : `${count} reglas personalizadas recargadas`,
      rulesError: (err) => `Error en reglas personalizadas: ${err}`,
      logsOpenError: (err) => `No se pudo abrir la carpeta de logs: ${err}`,
      profileSwitched: (profile) => `Perfil de escaneo: ${profile}`,
    },
    days: {
      today: "hoy",
      oneDay: "hace 1 día",
      nDays: (n) => `hace ${n} días`,
    },
    dev: {
      subtabs: {
        projects: "Proyectos",
        xcode: "Xcode",
        docker: "Docker",
        tools: "Herram.",
      },
      refreshAria: "Actualizar sección Dev",
      loadError: (err) => `Error al inspeccionar: ${err}`,
      cleanAction: "Limpiar",
      cleaningAction: "Limpiando…",
      deleteAction: "Eliminar",
      deletingAction: "Eliminando…",
      runAction: "Ejecutar",
      runningAction: "Ejecutando…",
      projects: {
        rootsTitle: "Carpetas Dev",
        addFolder: "Carpeta",
        scan: "Escanear",
        scanning: "Escaneando…",
        removeRootAria: (name) => `Quitar carpeta ${name}`,
        noRootsHint: "Añade una carpeta de código (ej.: ~/Projects) para hallar node_modules, target y .venv.",
        noRootsTitle: "Sin carpetas configuradas",
        noRootsDesc: "Añade tus carpetas de proyectos para detectar artefactos de compilación recuperables.",
        filterAll: "Todos",
        filter30: ">30d",
        filter90: ">90d",
        cleanOlder: (days) => `Limpiar >${days}d`,
        emptyTitle: "Sin artefactos encontrados",
        emptyDesc: "No se hallaron artefactos pesados (node_modules, target, .venv, build) en las carpetas monitoreadas.",
        filterEmptyTitle: "Sin proyectos en este filtro",
        filterEmptyDesc: "Elige otro rango de inactividad o escanea de nuevo.",
        summaryLine: (count, size) => `${count} proyectos · ${size}`,
        inactiveShort: (days) => (days === 0 ? "hoy" : `${days}d`),
        confirmTrashArtifact: (artifact, project, size) =>
          `¿Mover "${artifact}" de ${project} (${size}) a la Papelera?`,
        confirmTrashBulk: (count, size, days) =>
          `¿Mover ${count} artefactos de proyectos inactivos >${days}d (${size}) a la Papelera?`,
        rootAdded: (name) => `Carpeta "${name}" añadida`,
        rootRemoved: (name) => `Carpeta "${name}" quitada`,
        rootError: (err) => `Error al gestionar carpetas: ${err}`,
        scanError: (err) => `Fallo al escanear proyectos: ${err}`,
      },
      xcode: {
        notInstalledTitle: "Xcode no detectado",
        notInstalledDesc: "No se encontraron datos de Xcode ni simuladores en este Mac.",
        summaryTitle: "Xcode y Simuladores",
        allCleanTitle: "Xcode limpio",
        allCleanDesc: "No se encontraron cachés pesadas, simuladores no disponibles ni runtimes.",
        unavailableTitle: "Simuladores no disponibles",
        unavailableDesc: "Dispositivos huérfanos de versiones anteriores de Xcode.",
        cleanUnavailable: "Limpiar no disponibles",
        runtimesTitle: "Runtimes de Simulador",
        areasTitle: "Áreas de Xcode",
        categoryLabels: {
          derived_data: "DerivedData",
          archives: "Archivos",
          device_support: "DeviceSupport",
          simulator_caches: "Cachés",
          previews: "Previews",
        },
        moreCount: (n) => `+${n} más`,
        confirmUnavailable: (count, size) =>
          `¿Eliminar ${count} simuladores no disponibles (${size}) vía simctl?`,
        confirmRuntime: (name, size) =>
          `¿Eliminar runtime "${name}" (${size}) vía simctl?`,
        confirmTrashArea: (name, size) =>
          `¿Mover "${name}" (${size}) a la Papelera?`,
        unavailableCleaned: (count, size) =>
          `${count} simuladores eliminados (${size})`,
        runtimeDeleted: (name, size) =>
          `Runtime "${name}" eliminado (${size})`,
        actionError: (err) => `Error en Xcode: ${err}`,
      },
      docker: {
        notInstalledTitle: "Docker / OrbStack no detectado",
        notInstalledDesc: "Instala Docker Desktop u OrbStack para inspeccionar imágenes, contenedores y cachés.",
        stoppedTitle: "Daemon detenido",
        stoppedDesc: (engine) => `Inicia ${engine} para inspeccionar y limpiar recursos de contenedores.`,
        retry: "Reintentar",
        footprintLabel: "Uso en disco",
        reclaimableLabel: "Recuperable",
        resourcesTitle: "Recursos",
        activeOfTotal: (active, total) => `${active} activos de ${total}`,
        reclaimablePct: (size, pct) => `${size} (${pct}%)`,
        clean: "Limpiar",
        cleanStatus: "Limpio",
        readOnlyBadge: "Solo lectura",
        volumesSafetyNote: "Los volúmenes pueden contener bases de datos y nunca se limpian automáticamente.",
        kindLabels: {
          "build-cache": "Build Cache",
          images: "Imágenes",
          containers: "Contenedores",
          volumes: "Volúmenes Locales",
        },
        confirmPrune: (kindLabel, size) =>
          `¿Ejecutar prune permanente en ${kindLabel} (~${size} recuperables)?`,
        pruneSuccess: (size) => `Docker limpio: ${size} liberados`,
        pruneError: (err) => `Error al limpiar Docker: ${err}`,
      },
      tools: {
        brewTitle: "Homebrew",
        dryRunBadge: "Dry-run",
        brewNotInstalled: "Homebrew no fue detectado en este Mac.",
        brewClean: "Homebrew ya está limpio — sin elementos obsoletos.",
        brewOutdatedSummary: (count, size) => `${count} elementos antiguos · ~${size} recuperables`,
        showPreview: (count) => `Vista previa (${count})`,
        hidePreview: "Ocultar vista previa",
        runCleanup: "Ejecutar brew cleanup",
        autoremoveTitle: (count) => `${count} dependencias huérfanas (autoremove)`,
        runAutoremove: "Ejecutar brew autoremove",
        cachesTitle: "Cachés de Toolchains",
        cachesEmpty: "No se detectaron cachés pesadas de toolchains.",
        confirmBrewCleanup: (size) =>
          `¿Ejecutar "brew cleanup" permanentemente (~${size} recuperables)?`,
        confirmBrewAutoremove: (count) =>
          `¿Ejecutar "brew autoremove" para quitar ${count} dependencias huérfanas?`,
        confirmTrashCache: (name, size) =>
          `¿Mover caché "${name}" (${size}) a la Papelera?`,
        brewSuccess: (action, size) =>
          `${action} completado (${size})`,
        brewError: (err) => `Error en Homebrew: ${err}`,
        cacheTrashed: (name, size) =>
          `"${name}" (${size}) movida a la Papelera`,
      },
    },
    uninstaller: {
      title: "Desinstalador de Apps",
      refreshAria: "Actualizar apps instaladas",
      loading: "Escaneando apps instaladas y restos…",
      loadError: (err) => `Error al listar apps: ${err}`,
      retry: "Reintentar",
      searchPlaceholder: "Buscar apps…",
      searchAria: "Buscar apps instaladas",
      clearSearchAria: "Limpiar búsqueda",
      sortAria: "Ordenar apps",
      sortLargest: "Más grandes",
      sortName: "Nombre",
      summaryLine: (count, size) =>
        count === 1 ? `1 app · ${size}` : `${formatInt(count, "es")} apps · ${size}`,
      emptyTitle: "Sin apps encontradas",
      emptyDesc: "No se encontraron apps removibles en /Applications o ~/Applications.",
      searchEmptyTitle: "Sin apps coincidentes",
      searchEmptyDesc: "Prueba otro nombre de app o bundle ID.",
      resetSearch: "Limpiar búsqueda",
      runningBadge: "En ejecución",
      runningTooltip: "Cierra esta app antes de desinstalar para una eliminación limpia",
      calculatingSize: "Calculando…",
      leftoversSummary: (count, size) =>
        count === 1 ? `1 resto · ${size}` : `${count} restos · ${size}`,
      leftoversCountOnly: (count) => (count === 1 ? "1 resto" : `${count} restos`),
      appOnly: "Solo la app",
      appBundleBadge: "App",
      appBundleLockedAria: "Paquete de la app (siempre incluido)",
      leftoverToggleAria: (name) => `Incluir ${name}`,
      expandAppAria: (name, expanded) => (expanded ? `Contraer ${name}` : `Inspeccionar ${name}`),
      noLeftoversFound: "No se hallaron restos en ~/Library para esta app.",
      moveToTrashWithSize: (size) => `Mover a la Papelera (${size})`,
      confirmUninstall: (name, leftoverCount, size, isRunning) => {
        const base =
          leftoverCount > 0
            ? `¿Mover "${name}" y ${leftoverCount} ${leftoverCount === 1 ? "resto" : "restos"} (${size}) a la Papelera?`
            : `¿Mover "${name}" (${size}) a la Papelera?`;
        return isRunning ? `${base} Aviso: esta app está en ejecución — ciérrala primero.` : base;
      },
      uninstallSuccess: (name, size) => `"${name}" (${size}) movida a la Papelera`,
      uninstallPartial: (name, moved, failed) => {
        const movedPart =
          moved === 1
            ? "1 elemento movido a la Papelera"
            : `${moved} elementos movidos a la Papelera`;
        const failedPart =
          failed === 1
            ? "1 falló — puede requerir permisos"
            : `${failed} fallaron — puede requerir permisos`;
        return `"${name}": ${movedPart} (${failedPart})`;
      },
      uninstallAppFailed: (name, reason) => `No se pudo mover "${name}": ${reason}`,
      uninstallAppFailedWithLeftovers: (name, reason, moved) =>
        `No se pudo mover "${name}": ${reason} (${moved === 1 ? "1 resto movido" : `${moved} restos movidos`})`,
      uninstallUnknownFailure:
        "No se pudo mover la aplicación a la Papelera (puede requerir permisos de administrador).",
      uninstallError: (err) => `Error al desinstalar: ${err}`,
      dismissErrorAria: "Descartar error",
      kindLabels: {
        app_support: "App Support",
        caches: "Caché",
        preferences: "Preferencias",
        containers: "Containers",
        group_containers: "Grupos",
        logs: "Logs",
        saved_state: "Estado Guardado",
        launch_agents: "LaunchAgents",
        http_storages: "HTTP Storage",
        webkit: "WebKit",
      },
    },
  },
};

export function getCopy(lang: AppLanguage): CopyBundle {
  return BUNDLES[lang] ?? BUNDLES.en;
}

export function formatInt(value: number, lang: AppLanguage): string {
  return new Intl.NumberFormat(getCopy(lang).locale).format(value);
}

export function formatBytes(bytes: number, lang: AppLanguage): string {
  if (bytes <= 0) {
    return "0\u00A0MB";
  }
  const locale = getCopy(lang).locale;
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  const formatted =
    idx <= 1
      ? new Intl.NumberFormat(locale).format(Math.round(value))
      : new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(value);
  return `${formatted}\u00A0${units[idx]}`;
}

export function formatDays(days: number, lang: AppLanguage): string {
  const copy = getCopy(lang);
  if (days === 0) {
    return copy.days.today;
  }
  if (days === 1) {
    return copy.days.oneDay;
  }
  return copy.days.nDays(formatInt(days, lang));
}

export function formatSnapshotTimestamp(iso: string, lang: AppLanguage): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  return new Intl.DateTimeFormat(getCopy(lang).locale, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

export function formatSnapshotAge(iso: string, lang: AppLanguage): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const diffDays = Math.max(0, Math.floor((Date.now() - date.getTime()) / 86_400_000));
  return formatDays(diffDays, lang);
}
