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
  import { fadeAt, slideDown } from '$lib/motion';
  import { playAlert, registerWorker, reportVisible, unlockSound } from '$lib/notify';
  import SessionDialog from '$lib/components/SessionDialog.svelte';
  import CacheView from '$lib/components/CacheView.svelte';
  import SpecView from '$lib/components/SpecView.svelte';
  import Composer from '$lib/components/Composer.svelte';
  import { isOneShot } from '$lib/composer';
  import Feed from '$lib/components/Feed.svelte';
  import DraftSession from '$lib/components/DraftSession.svelte';
  import NewSessionDialog from '$lib/components/NewSessionDialog.svelte';
  import PlanCard from '$lib/components/PlanCard.svelte';
  import Providers from '$lib/components/Providers.svelte';
  import Usage from '$lib/components/Usage.svelte';
  import Skills from '$lib/components/Skills.svelte';
  import SkillDetail from '$lib/components/SkillDetail.svelte';
  import Settings from '$lib/components/Settings.svelte';
  import Status from '$lib/components/Status.svelte';
  import Sidebar from '$lib/components/Sidebar.svelte';
  import WorkingIndicator from '$lib/components/WorkingIndicator.svelte';
  import FigcraftView from '$lib/components/FigcraftView.svelte';
  import ProjectDrawer from '$lib/components/ProjectDrawer.svelte';
  import ProjectHeaderActions from '$lib/components/ProjectHeaderActions.svelte';
  import ProjectPage from '$lib/components/ProjectPage.svelte';
  import SessionMenu from '$lib/components/SessionMenu.svelte';
  import { Menu, RotateCw } from '@lucide/svelte';
  import { applyEvent, applySnapshot, emptyFeedState, statusOf, type FeedState } from '$lib/feed';
  import { firstThinkingSentence } from '$lib/compactFeed';
  import { chosenWindow } from '$lib/contextMeter';
  import { splitAttachments, toPromptFile, toPromptImage } from '$lib/images';
  import { modelIconId } from '$lib/brands';
  import { afterProjectDelete, cachePath, designPath, newPath, newSessionProjects, projectPath, projectTabOf, projectTabRedirect, sessionPath, skillPath, viewOf, viewPath, type Page, type View } from '$lib/route';

  let { children } = $props();
  /** The Skill page's SKILL.md path, which its component loads and the header shows. */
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
    subagent_tiers: {
      smol: [{ model: 'gemini-3.8-flash', reasoning_effort: null }],
      mid: [{ model: 'gemini-3.8-flash', reasoning_effort: null }],
      top: [{ model: 'gemini-3.8-flash', reasoning_effort: null }]
    },
    goldfish_tiers: { smol: [], mid: [], top: [] },
    proxy_compression: true,
    ponytail_default_level: 'full',
    todo_reminders: true,
    todo_reminders_max: 3,
    todo_auto_expand: true,
    todo_hide_when_done: true,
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
    ctx_spill_enabled: false,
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
  let drawer = $state(false);
  let projectDrawerOpen = $state(false);
  let settingsSaving = $state(false);
  let notice = $state<{ title: string; failed: boolean; sessionId: string } | null>(null);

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

  beforeNavigate((navigation) => {
    if (view === 'design' && navigation.to && !navigation.willUnload && navigation.to.url.pathname !== page.url.pathname) {
      navigation.cancel();
      window.location.assign(navigation.to.url.href);
    }
  });
  const projectOf = $derived(projects.find((project) => project.id === current?.projectId) ?? null);
  const scopeProject = $derived(projects.find((project) => project.id === scope) ?? null);
  const activeProject = $derived(scopeProject ?? projectOf ?? projects[0] ?? null);
  const draftOf = $derived(models.find((model) => model.id === draftModel) ?? null);
  const working = $derived(feed.status === 'working');
  const activeTail = $derived.by(() => {
    const tail = feed.items.at(-1);
    if (tail?.kind === 'thinking') {
      return { tool: 'thinking', title: tail.text?.trim() ? firstThinkingSentence(tail.text) : '' };
    }
    if (tail?.kind !== 'tool' || tail.finished) return { tool: '', title: '' };
    const title = typeof tail.display?.title === 'string' ? tail.display.title : '';
    return { tool: tail.tool || tail.name || '', title };
  });
  const activeTool = $derived(activeTail.tool);
  const activeToolTitle = $derived(activeTail.title);
  const currentModel = $derived(models.find((model) => model.id === current?.model) ?? null);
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
      const fallback = [...loadedSessions].sort((a, b) => b.updatedAt - a.updatedAt)[0];
      const wanted = page.params.session;
      const known = loadedSessions.some((session) => session.id === wanted);
      if (fallback && view === 'session' && !known) {
        await goto(sessionPath(fallback.projectId, fallback.id), { replaceState: true });
      }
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
      if (finished && document.visibilityState === 'visible') {
        const failed = finished.kind === 'error';
        notice = { title: failed ? 'The turn failed.' : 'The turn finished.', failed, sessionId: id };
        playAlert(failed);
      }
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
      const page = await api.history(id, log[0]?.seq ?? 0, PAGE);
      if (selected !== id) return;
      if (page.length === 0) {
        historyExhausted = true;
        return;
      }
      log = [...page, ...log];
      feed = { ...log.reduce(applyEvent, emptyFeedState()), status: feed.status, usage: feed.usage };
    } catch (cause) {
      fail(cause);
    } finally {
      loadingMore = false;
    }
  }

  function select(id: string) {
    drawer = false;
    const pick = sessions.find((session) => session.id === id);
    if (pick) void goto(sessionPath(pick.projectId, id));
  }

  function openView(next: Page) {
    drawer = false;
    void goto(viewPath(scope ?? projectOf?.id ?? projects[0]?.id ?? null, next));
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
    const projectId = scope ?? projects[0]?.id ?? null;
    if (projectId) return void goto(newPath(projectId));
    newProject = true;
    newOpen = true;
  }

  $effect(() => {
    if (view !== 'new' || !models.length || draftProject === scope) return;
    draftProject = scope;
    draftModel = models.some((entry) => entry.id === settings.default_model) ? settings.default_model : models[0].id;
  });

  async function sendDraft(text: string, files: File[], thoughtLevel: string) {
    const projectId = scope ?? projects[0]?.id;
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
    const latest = sessions
      .filter((session) => session.projectId === id)
      .sort((a, b) => b.updatedAt - a.updatedAt)[0];
    if (view === 'project') return void goto(projectPath(id, projectTab));
    const page = view === 'session' || view === 'new' || view === 'cache' || view === 'spec' ? 'settings' : view === 'skill' ? 'skills' : view;
    void goto(latest ? sessionPath(id, latest.id) : viewPath(id, page));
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
      if (selected === session.id) {
        const next = sessions.find((item) => item.projectId === session.projectId) ?? sessions[0];
        await goto(next ? sessionPath(next.projectId, next.id) : '/');
      }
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
</script>

<svelte:window onkeydown={(event) => { if (drawer && event.key === 'Escape') drawer = false; }} />

<div class="flex h-full">
  {#if drawer}
    <button
      class="drawer-scrim {view === 'design' ? '' : 'md:hidden'}"
      aria-label="Close sessions"
      onclick={() => (drawer = false)}
      transition:fadeAt
    ></button>
  {/if}

  {#if view !== 'design' || drawer}
    <aside
      class="drawer w-[var(--drawer-width)] shrink-0 {drawer ? 'open' : ''} {view === 'design'
        ? 'drawer-floating'
        : ''}"
    >
    <Sidebar
      {projects}
      projectId={scope}
      {sessions}
      {models}
      {statuses}
      {builds}
      selectedId={view === 'session' || view === 'cache' || view === 'spec' ? selected : null}
      draftModel={view === 'new' && scope ? draftModel : null}
      ondraft={() => { if (scope) void goto(newPath(scope)); }}
      settingsActive={view === 'settings'}
      statusActive={view === 'status'}
      providersActive={view === 'providers'}
      usageActive={view === 'usage'}
      onselect={select}
      onselectproject={selectProject}
      onnew={startSession}
      onnewproject={() => {
        newProject = true;
        newOpen = true;
      }}
      onrename={(session, title) => void renameSession(session, title)}
      ondelete={(session) => void deleteSession(session)}
      onsettings={() => openView('settings')}
      onstatus={() => openView('status')}
      onproviders={() => openView('providers')}
      onusage={() => openView('usage')}
    />
    </aside>
  {/if}

  <main class="flex min-w-0 flex-1 flex-col">
    <header class="flex h-14 shrink-0 items-center gap-3 border-b border-border px-4">
      <button class="btn {view === 'design' ? '' : 'md:hidden'}" aria-label="Open sessions" onclick={() => (drawer = true)}><Menu size={16} /></button>
      <SessionMenu session={current} project={projectOf} baseUrl={settings.base_url}>
        <h1 class="truncate text-[14px] font-semibold tracking-[-0.01em] text-fg-1">
          {view === 'new'
            ? 'New session'
            : view === 'settings'
              ? 'Settings'
            : view === 'status'
              ? 'Status'
            : view === 'providers'
              ? 'Providers'
              : view === 'skill'
                ? decodeURIComponent(page.params.name ?? 'Skills')
              : view === 'skills'
                ? 'Skills'
              : view === 'project'
                ? activeProject?.name ?? 'Project'
              : view === 'usage'
                ? 'Usage'
              : view === 'design'
                ? 'Design Canvas · FigCraft'
                : (current?.title ?? 'Emberloop')}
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
        <ProjectHeaderActions
          ontools={() => (projectDrawerOpen = true)}
          onopenproject={() => void goto(projectPath(activeProject.id, 'general'))}
        />
      {/if}

    </header>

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

    {#if notice}
      <div
        class="flex items-center gap-3 border-b px-4 py-2 text-[13px]"
        class:border-status-failed={notice.failed}
        class:border-border={!notice.failed}
        style={notice.failed ? 'background:var(--tool-failed-tint);color:var(--failed-fg)' : 'background:var(--surface-1);color:var(--fg-2)'}
        transition:slideDown
      >
        <span class="flex-1">{notice.title}</span>
        {#if notice.sessionId !== selected}
          <button class="text-[12px] underline" onclick={() => select(notice?.sessionId ?? '')}>Open</button>
        {/if}
        <button class="text-[12px] underline" onclick={() => (notice = null)}>Dismiss</button>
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
      />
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
      <Feed {feed} projectId={current.projectId} sessionId={current.id} {hasMore} {loadingMore} onloadmore={loadEarlier} />
      <div class="px-4">
        <div class="w-full pb-1">
          <PlanCard
            items={feed.todos}
            autoExpand={settings.todo_auto_expand}
            hideWhenDone={settings.todo_hide_when_done}
          />
          <WorkingIndicator status={feed.status} tool={activeTool} intent={activeToolTitle} class="pb-1" />
        </div>
      </div>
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

{#if activeProject}
  <ProjectDrawer
    project={activeProject}
    open={projectDrawerOpen}
    onclose={() => (projectDrawerOpen = false)}
    onupdate={(project) => {
      projects = projects.map((existing) => (existing.id === project.id ? project : existing));
    }}
    onopendesign={() => {
      // The design canvas owns its own window: the installed app has no URL bar to come back with.
      window.open(designPath(activeProject.id, selected ?? designSession), '_blank', 'noopener');
    }}
  />
{/if}
