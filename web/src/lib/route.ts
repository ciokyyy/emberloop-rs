
export type View = 'session' | 'new' | 'settings' | 'providers' | 'usage' | 'status' | 'skills' | 'skill' | 'cache' | 'design' | 'spec' | 'project';

/** A tab of the Project page; the URL owns which one shows. */
export type ProjectTab = 'general' | 'rules' | 'mcp' | 'env' | 'skills';

export const PROJECT_TABS: ProjectTab[] = ['general', 'rules', 'mcp', 'env', 'skills'];

/** A page hung on a Project, as opposed to a Session, its cache page or the new-Session draft. */
export type Page = Exclude<View, 'session' | 'new' | 'cache' | 'skill' | 'spec' | 'project'>;

export const sessionPath = (projectId: string, sessionId: string) => `/p/${projectId}/s/${sessionId}`;

export const cachePath = (projectId: string, sessionId: string) => `${sessionPath(projectId, sessionId)}/cache`;

/** The spec page of a Session's build: tickets, parked questions and the log tail. */
export const specPath = (projectId: string, sessionId: string) => `${sessionPath(projectId, sessionId)}/spec`;

/** newPath is the draft: a Session that exists only once the first prompt is sent. */
export const newPath = (projectId: string) => `/p/${projectId}/new`;

/** One Skill's page, hung on the Project whose list it was opened from. */
export const skillPath = (projectId: string, name: string) => `/p/${projectId}/skills/${name}`;

/** Path to the project's FigCraft design system view; the Session it was opened from stays the agent. */
export const designPath = (projectId: string, sessionId?: string | null) =>
  sessionId ? `/p/${projectId}/design?session=${sessionId}` : `/p/${projectId}/design`;
export const viewPath = (projectId: string | null, view: Page) =>
  projectId ? `/p/${projectId}/${view}` : `/${view}`;

export const projectPath = (projectId: string, tab: ProjectTab) => `/p/${projectId}/project/${tab}`;

export function projectTabOf(tab: string | null | undefined): ProjectTab {
  return PROJECT_TABS.includes(tab as ProjectTab) ? (tab as ProjectTab) : 'general';
}

/** projectTabRedirect sends a Project view that moved into the Project page to its tab. */
export function projectTabRedirect(projectId: string, view: View): string | null {
  if (view === 'skills') return projectPath(projectId, 'skills');
  return null;
}

/** viewOf names the view the router matched; anything else is a Session. */
export function viewOf(routeId: string | null | undefined): View {
  if (routeId?.endsWith('/new')) return 'new';
  if (routeId?.endsWith('/cache')) return 'cache';
  if (routeId?.endsWith('/project/[tab]')) return 'project';
  if (routeId?.endsWith('/spec')) return 'spec';
  if (routeId?.endsWith('/settings')) return 'settings';
  if (routeId?.endsWith('/providers')) return 'providers';
  if (routeId?.endsWith('/usage')) return 'usage';
  if (routeId?.endsWith('/status')) return 'status';
  if (routeId?.endsWith('/skills/[name]')) return 'skill';
  if (routeId?.endsWith('/skills')) return 'skills';
  if (routeId?.endsWith('/design')) return 'design';
  return 'session';
}

/** newSessionProjects is what the sidebar lists: one Project when the URL scopes one, every
 * Project otherwise. */
export function newSessionProjects<T extends { id: string }>(scope: string | null, projects: T[]): T[] {
  return scope ? projects.filter((project) => project.id === scope) : projects;
}

/** afterProjectDelete is where the UI goes once a Project is gone: the next one, or the empty state. */
export function afterProjectDelete(remaining: { id: string }[]): string {
  const next = remaining[0];
  return next ? projectPath(next.id, 'general') : '/';
}
