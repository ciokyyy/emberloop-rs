<script lang="ts">
  import '../app.css';
  import { beforeNavigate, goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount } from 'svelte';
  import { api, eventsUrl, statusEventsUrl } from '$lib/api';
  import { pollBuilds } from '$lib/buildPoll';
  import type {
    BuildSummary,
    Model,
    Project,
    Session,
    SessionEvent,
    SessionStatus,
    Settings as SettingsDto
  } from '$lib/api/types';
  import { slideDown } from '$lib/motion';
  import { playAlert, registerWorker, reportVisible, unlockSound } from '$lib/notify';
  import SessionDialog from '$lib/components/SessionDialog.svelte';
  import CacheView from '$lib/components/CacheView.svelte';
  import SpecView from '$lib/components/SpecView.svelte';
  import Composer from '$lib/components/Composer.svelte';
  import { isOneShot } from '$lib/composer';
  import Feed from '$lib/components/Feed.svelte';
  import DraftSession from '$lib/components/DraftSession.svelte';
  import NewSessionDialog from '$lib/components/NewSessionDialog.svelte';
  import Providers from '$lib/components/Providers.svelte';
  import Usage from '$lib/components/Usage.svelte';
  import Skills from '$lib/components/Skills.svelte';
  import SkillDetail from '$lib/components/SkillDetail.svelte';
  import Settings from '$lib/components/Settings.svelte';
  import Status from '$lib/components/Status.svelte';
  import ProjectBar from '$lib/components/ProjectBar.svelte';
  import SessionList from '$lib/components/SessionList.svelte';
  import FigcraftView from '$lib/components/FigcraftView.svelte';
  import Sidebar from '$lib/components/Sidebar.svelte';
  import ProjectHeaderActions from '$lib/components/ProjectHeaderActions.svelte';
  import ProjectPage from '$lib/components/ProjectPage.svelte';
  import SessionMenu from '$lib/components/SessionMenu.svelte';
  import QuotaLine from '$lib/components/QuotaLine.svelte';
  import { quotaProvider } from '$lib/models';
  import { ChevronLeft, RotateCw } from '@lucide/svelte';
  import { applyEvent, applySnapshot, emptyFeedState, statusOf, type FeedState } from '$lib/feed';
  import { loadToTurnStart } from '$lib/history';
  import { chosenWindow } from '$lib/contextMeter';
  import { splitAttachments, toPromptFile, toPromptImage } from '$lib/images';
  import { modelIconId } from '$lib/brands';
  import { afterProjectDelete, afterSessionDeletePath, cachePath, chosenDraftModel, designPath, missingSessionPath, newPath, newSessionProjects, projectPath, projectSwitchPath, projectTabOf, projectTabRedirect, sessionPath, skillPath, viewOf, viewPath, type Page, type View } from '$lib/route';

  let { children } = $props();
  let skillPathText = $state('');
  let projects = $state<Project[]>([]);
  let sessions = $state<Session[]>([]);
  let models = $state<Model[]>([]);
  let detailsOpen = $state(false);
  let detailsTab = $state<'model' | 'context'>('model');
  let settings = $state<SettingsDto>({
    title_generation: true,
    title_model: 'openrouter/openrouter/free',
    default_model: 'gemini-3.8-flash',
    spec_reviewer: [{ model: 'gemini-3.8-flash', reasoning_effort: null }],
    standards_reviewer: [{ model: 'gemini-3.8-flash', reasoning_effort: null }],
    design_reviewer: [{ model: 'gemini-4-hydrogen', reasoning_effort: 'high' }],
    subagent_tiers: {
      smol: [{ model: 'gemini-3.8-flash', reasoning_effort: null }],
      mid: [{ model: 'gemini-3.8-flash', reasoning_effort: null }],
      top: [{ model: 'gemini-3.8-flash', reasoning_effort: null }]
    },
    goldfish_tiers: { smol: [], mid: [], top: [] },
    proxy_compression: true,
    ponytail_default_level: 'full',
    max_context_limit: 20,
    min_pressure_benefit_tokens: 0,
    emergency_threshold_percent: 25,
    preserve_recent_messages: 4,
    protected_tools: [],
    inject_tool: true,
    inject_nudge: true,
    tier2_trigger: 1000,
    tier3_trigger: 2000,
    base_url: '',
    allowed_roots: []
  });
  let log = $state<SessionEvent[]>([]);
  let feed = $state<FeedState>(emptyFeedState());
  let loadingMore = $state(false);
  let historyExhausted = $state(false);
  let statuses = $state<Record<string, SessionStatus>>({});
  let builds = $state<Map<string, BuildSummary>>(new Map());
  let loading = $state(true);
  let error = $state('');
  let newOpen = $state(false);
  let newProject = $state(false);
  let draftModel = $state('');
  let draftProject: string | null = null;
  let settingsSaving = $state(false);

  let source: EventSource | null = null;
  let statusSource: EventSource | null = null;
  let sessionsRefreshedAt = 0;
  let retry: ReturnType<typeof setTimeout> | null = null;
  let frame: number | null = null;
  let flush: (() => void) | null = null;
  let sendChain: Promise<void> = Promise.resolve();
  let inFlightSends = 0;
  let optSeq = 0;
  const PAGE = 8;
  const view = $derived<View>(viewOf(page.route.id));
  const selected = $derived(page.params.session ?? null);
  const designSession = $derived(view === 'design' ? page.url.searchParams.get('session') : null);
  const hasMore = $derived(!historyExhausted && (log[0]?.seq ?? 1) > 1);
  const current = $derived(sessions.find((session) => session.id === selected) ?? null);
  const scope = $derived(page.params.project ?? null);
  const listed = $derived(newSessionProjects(scope, projects));
  const projectTab = $derived(projectTabOf(page.params.tab));

  $effect(() => {
    if (!scope) return;
    const target = projectTabRedirect(scope, view);
    if (target) void goto(target, { replaceState: true });
  });

  let wide = $state(false);
  $effect(() => {
    const query = window.matchMedia('(min-width: 1024px)');
    const update = () => (wide = query.matches);
    update();
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  });
  $effect(() => {
    if (wide && scope && view === 'project' && projectTab === 'sessions') void goto(projectPath(scope, 'general'), { replaceState: true });
  });

  beforeNavigate((navigation) => {
    if (view === 'design' && navigation.to && !navigation.willUnload && navigation.to.url.pathname !== page.url.pathname) {
      navigation.cancel();
      window.location.assign(navigation.to.url.href);
    }
  });
  const projectOf = $derived(projects.find((project) => project.id === current?.projectId) ?? null);
  const scopeProject = $derived(projects.find((project) => project.id === scope) ?? null);
  let lastProject = $state<string | null>(null);
  try { lastProject = localStorage.getItem('emberloop-rs:last-project'); } catch {}
  $effect(() => {
    if (!scope) return;
    lastProject = scope;
    try { localStorage.setItem('emberloop-rs:last-project', scope); } catch {}
  });
  const rememberedProject = $derived(projects.find((project) => project.id === lastProject) ?? null);
  const activeProject = $derived(scopeProject ?? projectOf ?? rememberedProject ?? projects[0] ?? null);
  const draftOf = $derived(models.find((model) => model.id === draftModel) ?? null);
  const working = $derived(feed.status === 'working');
  const currentModel = $derived(models.find((model) => model.id === current?.model) ?? null);
  const liveThinking = $derived(currentModel?.source !== 'agy' && currentModel?.source !== 'claude');
  const contextSize = $derived(chosenWindow(currentModel?.context_window, feed.usage?.window));


  const fail = (cause: unknown) => (error = cause instanceof Error ? cause.message : String(cause));

  onMount(() => {
    void boot();
    openStatusStream();
    void registerWorker();
    const gesture = () => unlockSound();
    window.addEventListener('pointerdown', gesture, { once: true });
    window.addEventListener('keydown', gesture, { once: true });
    const stopBuilds = pollBuilds(api.builds, (next) => (builds = next));
    return () => {
      closeStream();
      statusSource?.close();
      stopBuilds();
      window.removeEventListener('pointerdown', gesture);
      window.removeEventListener('keydown', gesture);
    };
  });

  async function boot() {
    try {
      const [loadedProjects, loadedSessions, loadedModels, loadedSettings] = await Promise.all([
        api.listProjects(),
        api.listSessions(),
        api.listModels(),
        api.getSettings()
      ]);
      projects = loadedProjects;
      sessions = loadedSessions;
      models = loadedModels;
      settings = loadedSettings;
      const redir = missingSessionPath(loadedSessions, view, page.params.session);
      if (redir) await goto(redir, { replaceState: true });
    } catch (cause) {
      fail(cause);
    } finally {
      loading = false;
    }
  }

  function closeStream() {
    if (retry) clearTimeout(retry);
    retry = null;
    if (frame !== null) cancelAnimationFrame(frame);
    frame = null;
    flush?.();
    flush = null;
    source?.close();
    source = null;
  }

  function openStatusStream() {
    const stream = new EventSource(statusEventsUrl());
    let queued: Record<string, SessionStatus> = {};
    let scheduled = false;
    const apply = () => {
      scheduled = false;
      const batch = queued;
      queued = {};
      const changed = Object.entries(batch).filter(([id, state]) => statuses[id] !== state);
      if (changed.length > 0) statuses = { ...statuses, ...Object.fromEntries(changed) };
      const known = new Set(sessions.map((session) => session.id));
      if (Object.keys(batch).some((id) => !known.has(id))) void refreshSessions();
    };
    stream.addEventListener('status', (message) => {
      try {
        const frame = JSON.parse((message as MessageEvent).data) as {
          sessionId: string;
          status?: { state?: unknown };
        };
        queued[frame.sessionId] = statusOf(frame.status?.state);
        if (!scheduled) {
          scheduled = true;
          requestAnimationFrame(apply);
        }
      } catch {
      }
    });
    statusSource = stream;
  }

  async function refreshSessions() {
    if (Date.now() - sessionsRefreshedAt < 5000) return;
    sessionsRefreshedAt = Date.now();
    try {
      sessions = await api.listSessions();
    } catch (cause) {
      fail(cause);
    }
  }

  function openStream(id: string, startAfter = 0) {
    if (selected !== id) return;
    closeStream();
    let after = startAfter;
    const openedAt = Date.now();
    let pending: SessionEvent[] = [];
    const apply = () => {
      frame = null;
      flush = null;
      if (selected !== id || pending.length === 0) {
        pending = [];
        return;
      }
      const batch = pending;
      pending = [];
      for (const event of batch) {
        if (event.kind === 'session_title' && typeof event.data.title === 'string') {
          sessions = sessions.map((session) => session.id === id ? { ...session, title: event.data.title as string } : session);
        }
      }
      if (batch.some((event) => event.kind === 'notice' && event.data.action === 'subagent_created')) {
        void api.listSessions().then((updated) => { sessions = updated; }).catch((cause) => { error = String(cause); });
      }
      log = [...log, ...batch];
      const finished = batch.find(
        (event) => event.at >= openedAt && (event.kind === 'error' || (event.kind === 'status' && event.data.state === 'idle'))
      );
      if (finished && document.visibilityState === 'visible') playAlert(finished.kind === 'error');
      feed = batch.reduce(applyEvent, feed);
    };
    const schedule = () => {
      if (flush) return;
      flush = () => {
        if (frame !== null) cancelAnimationFrame(frame);
        apply();
      };
      frame = requestAnimationFrame(flush);
    };
    const stream = new EventSource(eventsUrl(id, after, after === 0 ? PAGE : 0));
    stream.onmessage = (message) => {
      try {
        const event = JSON.parse(message.data) as SessionEvent;
        if (event.sessionId !== id) return;
        pending.push(event);
        after = Math.max(after, event.seq);
        schedule();
      } catch {
      }
    };
    stream.addEventListener('snapshot', (message) => {
      apply();
      if (selected !== id) return;
      try {
        const next = applySnapshot(feed, JSON.parse((message as MessageEvent).data));
        feed = next;
        statuses = { ...statuses, [id]: next.status };
      } catch {
      }
    });
    stream.onerror = () => {
      stream.close();
      if (selected !== id) return;
      retry = setTimeout(() => openStream(id, after), 1000);
    };
    source = stream;
  }

  async function loadEarlier() {
    const id = selected;
    if (!id || loadingMore || !hasMore) return;
    loadingMore = true;
    try {
      const next = await loadToTurnStart(log, (before, limit) => api.history(id, before, limit), PAGE);
      if (selected !== id) return;
      if (next.length === log.length) {
        historyExhausted = true;
        return;
      }
      log = next;
      feed = { ...log.reduce(applyEvent, emptyFeedState()), status: feed.status, usage: feed.usage };
    } catch (cause) {
      fail(cause);
    } finally {
      loadingMore = false;
    }
  }

  function select(id: string) {
    const pick = sessions.find((session) => session.id === id);
    if (pick) void goto(sessionPath(pick.projectId, id));
  }

  function openView(next: Page) {
    void goto(viewPath(activeProject?.id ?? null, next));
  }

  function openCache() {
    if (!current) return;
    detailsOpen = false;
    void goto(cachePath(current.projectId, current.id));
  }
  $effect(() => {
    reportVisible(selected);
    return () => reportVisible(null);
  });

  $effect(() => {
    const id = selected;
    log = [];
    historyExhausted = false;
    feed = emptyFeedState();
    if (!id) {
      closeStream();
      return;
    }
    openStream(id);
    return () => closeStream();
  });

  function startSession() {
    if (activeProject) return void goto(newPath(activeProject.id));
    newProject = true;
    newOpen = true;
  }

  $effect(() => {
    if (view !== 'new' || !models.length || draftProject === scope) return;
    draftProject = scope;
    draftModel = chosenDraftModel(models, settings.default_model);
  });

  async function sendDraft(text: string, files: File[], thoughtLevel: string) {
    const projectId = activeProject?.id;
    if (!projectId) throw new Error('Choose a Project first.');
    if (!draftModel) throw new Error('Choose a model first.');
    const split = splitAttachments(files);
    const images = await Promise.all(split.images.map(toPromptImage));
    const documents = await Promise.all(split.files.map(toPromptFile));
    const created = await api.createSession(projectId, undefined, draftModel, thoughtLevel || undefined);
    sessions = [created, ...sessions];
    await api.prompt(created.id, text, images, documents);
    try { localStorage.removeItem(`emberloop-rs:draft:draft:${projectId}`); } catch {}
    await goto(sessionPath(projectId, created.id));
  }

  async function createSession(input: {
    projectId?: string;
    root?: string;
    model?: string;
    thoughtLevel?: string;
  }) {
    let projectId = input.projectId;
    if (input.root) {
      const name = input.root.split('/').filter(Boolean).at(-1) ?? 'project';
      const project = await api.createProject(name, input.root);
      projects = [...projects, project];
      projectId = project.id;
    }
    if (!projectId) throw new Error('Choose a Project or enter a path.');
    await goto(newPath(projectId));
  }

  async function cloneProject(repo: string, location: string) {
    const project = await api.cloneProject(repo, location);
    projects = [...projects, project];
    await goto(newPath(project.id));
  }

  function selectProject(id: string) {
    void goto(projectSwitchPath(id, sessions, view, projectTab));
  }
  async function renameSession(session: Session, title: string) {
    if (title === session.title) return;
    try {
      const updated = await api.updateSession(session.id, { title });
      sessions = sessions.map((item) => (item.id === session.id ? updated : item));
    } catch (cause) {
      fail(cause);
    }
  }

  async function deleteSession(session: Session) {
    try {
      await api.deleteSession(session.id);
      sessions = sessions.filter((item) => item.id !== session.id);
      const nextPath = afterSessionDeletePath(sessions, session.id, selected, session.projectId);
      if (nextPath) await goto(nextPath);
    } catch (cause) {
      fail(cause);
    }
  }

  async function deleteProject(project: Project) {
    await api.deleteProject(project.id);
    projects = projects.filter((existing) => existing.id !== project.id);
    sessions = sessions.filter((session) => session.projectId !== project.id);
    await goto(afterProjectDelete(projects));
  }

  async function sendPrompt(text: string, files: File[]) {
    const targetSession = selected;
    if (!targetSession) throw new Error('Select a Session first.');
    const isSteer = working || inFlightSends > 0;
    const optId = `opt-${++optSeq}`;
    const split = splitAttachments(files);
    const imagesCount = split.images.length || undefined;
    feed = {
      ...feed,
      status: isSteer ? feed.status : 'working',
      items: [
        ...feed.items,
        isSteer
          ? { id: optId, kind: 'steer', text, imagesCount, route: 'pending', optimistic: true }
          : { id: optId, kind: 'user', text, imagesCount, optimistic: true }
      ]
    };
    if (!isSteer) statuses = { ...statuses, [targetSession]: 'working' };
    inFlightSends += 1;
    const job = sendChain
      .catch(() => {})
      .then(async () => {
        const images = await Promise.all(split.images.map(toPromptImage));
        const documents = await Promise.all(split.files.map(toPromptFile));
        if (isSteer) await api.steer(targetSession, text, images, documents);
        else await api.prompt(targetSession, text, images, documents);
      });
    sendChain = job;
    try {
      await job;
    } catch (cause) {
      if (selected === targetSession) {
        const hadOtherWork = working && inFlightSends > 1;
        feed = {
          ...feed,
          items: feed.items.filter((item) => item.id !== optId),
          status: !isSteer && !hadOtherWork ? 'idle' : feed.status
        };
        if (!isSteer && !hadOtherWork) statuses = { ...statuses, [targetSession]: 'idle' };
      }
      throw cause;
    } finally {
      inFlightSends = Math.max(0, inFlightSends - 1);
    }
  }

  async function applyModel(input: { model: string; thoughtLevel: string }) {
    if (!selected) throw new Error('Select a Session first.');
    const updated = await api.updateSession(selected, input);
    sessions = sessions.map((item) => item.id === updated.id ? updated : item);
  }

  async function cancel() {
    if (!selected) return;
    try {
      await api.cancel(selected);
      feed = { ...feed, status: 'idle' };
      statuses = { ...statuses, [selected]: 'idle' };
    } catch (cause) {
      fail(cause);
    }
  }

  async function saveSettings(next: SettingsDto) {
    const previous = settings;
    settings = next;
    settingsSaving = true;
    try {
      settings = await api.updateSettings(next);
    } catch (cause) {
      settings = previous;
      fail(cause);
    } finally {
      settingsSaving = false;
    }
  }

  const heading = $derived(
    view === 'new' ? 'New session'
    : view === 'settings' ? 'Settings'
    : view === 'status' ? 'Status'
    : view === 'providers' ? 'Providers'
    : view === 'skill' ? decodeURIComponent(page.params.name ?? 'Skills')
    : view === 'skills' ? 'Skills'
    : view === 'project' ? activeProject?.name ?? 'Project'
    : view === 'usage' ? 'Usage'
    : view === 'design' ? 'Design Canvas · FigCraft'
    : (current?.title ?? 'Emberloop')
  );
</script>

<svelte:head><title>{heading} · Emberloop</title></svelte:head>

<div class="flex h-full">
  {#if view !== 'design'}
    <Sidebar
      {projects}
      projectId={activeProject?.id ?? null}
      selectedId={selected}
      {models}
      {sessions}
      {statuses}
      {builds}
      onselect={select}
      onrename={(session, title) => void renameSession(session, title)}
      ondelete={(session) => void deleteSession(session)}
      onselectproject={selectProject}
      onnew={startSession}
      onnewproject={() => {
        newProject = true;
        newOpen = true;
      }}
      onprojectsettings={() => activeProject && void goto(projectPath(activeProject.id, 'general'))}
      onsettings={() => openView('settings')}
      onstatus={() => openView('status')}
      onproviders={() => openView('providers')}
      onusage={() => openView('usage')}
    />
  {/if}
  <main class="flex min-w-0 flex-1 flex-col">
    <header class="flex h-14 shrink-0 items-center gap-3 border-b border-border px-4">
      {#if view === 'project' && activeProject}
        <ProjectBar
          {projects}
          projectId={scope}
          onselectproject={selectProject}
          onnew={startSession}
          onnewproject={() => {
            newProject = true;
            newOpen = true;
          }}
          onsettings={() => openView('settings')}
          onstatus={() => openView('status')}
          onproviders={() => openView('providers')}
          onusage={() => openView('usage')}
        />
      {:else}
        {#if activeProject}
          <a class="btn lg:hidden" href={projectPath(activeProject.id, 'sessions')} aria-label="Back to Sessions" title="Sessions"><ChevronLeft size={16} /></a>
        {/if}
      <SessionMenu session={current} project={projectOf} baseUrl={settings.base_url}>
        <h1 class="truncate text-[14px] font-semibold tracking-[-0.01em] text-fg-1">
          {heading}
        </h1>
        <div class="truncate text-[12px] text-fg-3">
          {view === 'new'
            ? scopeProject ? `${scopeProject.name} · ${scopeProject.root}` : ''
            : view === 'skill'
              ? skillPathText
            : view === 'project'
              ? '/ Project settings'
            : view === 'design' && activeProject
              ? `${activeProject.name} · ${activeProject.root}`
              : view === 'session' && projectOf ? `${projectOf.name} · ${projectOf.root}` : ''}
        </div>
      </SessionMenu>

      <button
        type="button"
        class="grid size-8 shrink-0 place-items-center rounded-xl border border-border bg-surface-1 text-fg-2 hover:bg-surface-3 hover:text-fg-1"
        aria-label="Reload app"
        title="Reload"
        onclick={() => window.location.reload()}
      >
        <RotateCw class="size-4" />
      </button>
      {#if activeProject}
        <div class="lg:hidden">
          <ProjectHeaderActions
            onopenproject={() => void goto(projectPath(activeProject.id, 'general'))}
          />
        </div>
      {/if}
      {/if}

    </header>
    {#if view === 'session'}
      <QuotaLine provider={quotaProvider(currentModel)} {working} />
    {/if}

    {#if error}
      <div
        class="flex items-center gap-3 border-b border-status-failed px-4 py-2 text-[13px]"
        style="background:var(--tool-failed-tint);color:var(--failed-fg)"
        transition:slideDown
      >
        <span class="flex-1">{error}</span>
        <button class="text-[12px] underline" onclick={() => (error = '')}>Dismiss</button>
      </div>
    {/if}

    {#if view === 'settings'}
      <Settings
        {settings}
        {models}
        saving={settingsSaving}
        onsave={(next) => void saveSettings(next)}
      />
    {:else if view === 'providers'}
      <Providers onmodels={(list) => (models = list)} />
    {:else if view === 'skills'}
      <Skills projectId={activeProject?.id ?? null}
        onopen={(name) => { if (activeProject) void goto(skillPath(activeProject.id, name)); }} />
    {:else if view === 'skill' && activeProject}
      <SkillDetail name={decodeURIComponent(page.params.name ?? '')} bind:path={skillPathText}
        onback={() => openView('skills')} />
    {:else if view === 'usage'}
      <Usage />
    {:else if view === 'status'}
      <Status />
    {:else if view === 'design' && activeProject}
      <FigcraftView
        project={activeProject}
        {sessions}
        currentSessionId={designSession}
        onbacktofeed={(sid) => window.location.assign(sessionPath(activeProject.id, sid))}
      />
    {:else if view === 'project' && activeProject}
      <ProjectPage
        project={activeProject}
        tab={projectTab}
        sessionCount={sessions.filter((session) => session.projectId === activeProject.id).length}
        onupdate={(project) => {
          projects = projects.map((existing) => (existing.id === project.id ? project : existing));
        }}
        ondelete={deleteProject}
        onskillopen={(name) => void goto(skillPath(activeProject.id, name))}
        onopendesign={() => {
          // The design canvas owns its own window: the installed app has no URL bar to come back with.
          window.open(designPath(activeProject.id, selected ?? designSession), '_blank', 'noopener');
        }}
      >
        <SessionList
          {projects}
          projectId={activeProject.id}
          {sessions}
          {models}
          {statuses}
          {builds}
          onselect={select}
          onrename={(session, title) => void renameSession(session, title)}
          ondelete={(session) => void deleteSession(session)}
        />
      </ProjectPage>
    {:else if loading}
      <div class="grid flex-1 place-items-center text-[13px] text-fg-3">Loading…</div>
    {:else if view === 'cache' && current}
      <CacheView sessionId={current.id} status={feed.status} />
    {:else if view === 'spec' && current}
      <SpecView sessionId={current.id} />
    {:else if view === 'new'}
      {#key scope}
        <DraftSession sessionId={`draft:${scope ?? ''}`} {models}
          bind:model={draftModel} onsubmit={sendDraft} />
      {/key}
    {:else if current}
      <Feed {feed} projectId={current.projectId} sessionId={current.id} {liveThinking} {hasMore} {loadingMore} onloadmore={loadEarlier} />
      {#key selected}
        {#if isOneShot(current.reviewerRole)}
          <p class="px-4 pb-3 text-center text-[12px] text-fg-3">One-shot Goldfish: ask the main Session for follow-up.</p>
        {:else}
        <Composer
          sessionId={selected ?? ''}
          working={working}
          contextUsed={feed.usage?.used ?? null}
          {contextSize}
          model={currentModel?.label ?? current.model}
          providerIcon={currentModel ? modelIconId(currentModel) : ''}
          imageInput={currentModel?.image_input ?? false}
          ondetails={(tab) => { detailsTab = tab; detailsOpen = true; }}
          onsubmit={sendPrompt}
          oncancel={cancel}
        />
        {/if}
        <SessionDialog bind:open={detailsOpen} bind:tab={detailsTab} {models}
          model={current.model} thoughtLevel={current.thoughtLevel ?? ''}
          used={feed.usage?.used ?? null} size={contextSize} breakdown={feed.usage?.breakdown ?? null}
          disabled={working} onapply={applyModel} oncache={openCache} sessionId={selected ?? ''} />
      {/key}
    {:else}
      <div class="grid flex-1 place-items-center">
        <div class="flex flex-col items-center gap-3 text-center">
          <p class="text-[13px] text-fg-3">No Session selected. Create one to start.</p>
          <button class="btn btn-pri" onclick={startSession}>New session</button>
        </div>
      </div>
    {/if}
  </main>
</div>

{@render children()}

<NewSessionDialog
  bind:open={newOpen}
  projects={listed}
  newProject={newProject}
  {models}
  defaultModel={settings.default_model}
  oncreate={createSession}
  onclone={cloneProject}
/>

