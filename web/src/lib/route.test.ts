import { describe, expect, it } from 'vitest';
import { afterProjectDelete, cachePath, newPath, newSessionProjects, projectPath, projectTabOf, projectTabRedirect, sessionPath, skillPath, specPath, viewOf, viewPath } from './route';

describe('route', () => {
  it('builds the paths the Go app uses', () => {
    expect(sessionPath('p1', 's1')).toBe('/p/p1/s/s1');
    expect(viewPath('p1', 'settings')).toBe('/p/p1/settings');
    expect(viewPath(null, 'providers')).toBe('/providers');
    expect(viewPath('p1', 'status')).toBe('/p/p1/status');
    expect(viewPath(null, 'status')).toBe('/status');
    expect(newPath('p1')).toBe('/p/p1/new');
    expect(cachePath('p1', 's1')).toBe('/p/p1/s/s1/cache');
    expect(specPath('p1', 's1')).toBe('/p/p1/s/s1/spec');
    expect(skillPath('p1', 'research')).toBe('/p/p1/skills/research');
  });

  it('builds and parses the Project page tabs', () => {
    expect(projectPath('p1', 'general')).toBe('/p/p1/project/general');
    expect(projectPath('p1', 'rules')).toBe('/p/p1/project/rules');
    expect(projectPath('p1', 'mcp')).toBe('/p/p1/project/mcp');
    expect(projectPath('p1', 'env')).toBe('/p/p1/project/env');
    expect(projectPath('p1', 'skills')).toBe('/p/p1/project/skills');
    expect(viewOf('/p/[project]/project/[tab]')).toBe('project');
    expect(projectTabOf('rules')).toBe('rules');
    expect(projectTabOf(undefined)).toBe('general');
    expect(projectTabOf('bogus')).toBe('general');
  });

  it('redirects a view that moved into the Project page', () => {
    expect(projectTabRedirect('p1', 'skills')).toBe('/p/p1/project/skills');
    expect(projectTabRedirect('p1', 'usage')).toBeNull();
  });

  it('goes to the next Project after a delete, or the empty state', () => {
    expect(afterProjectDelete([])).toBe('/');
    expect(afterProjectDelete([{ id: 'p2' }])).toBe('/p/p2/project/general');
  });

  it('names the view from the route the router matched', () => {
    expect(viewOf('/p/[project]/s/[session]')).toBe('session');
    expect(viewOf('/p/[project]/new')).toBe('new');
    expect(viewOf('/p/[project]/s/[session]/cache')).toBe('cache');
    expect(viewOf('/p/[project]/s/[session]/spec')).toBe('spec');
    expect(viewOf('/p/[project]/settings')).toBe('settings');
    expect(viewOf('/settings')).toBe('settings');
    expect(viewOf('/providers')).toBe('providers');
    expect(viewOf('/status')).toBe('status');
    expect(viewOf('/p/[project]/status')).toBe('status');
    expect(viewOf('/p/[project]/skills')).toBe('skills');
    expect(viewOf('/p/[project]/skills/[name]')).toBe('skill');
    expect(viewOf('/')).toBe('session');
    expect(viewOf(null)).toBe('session');
  });
});

describe('newSessionProjects', () => {
  const projects = [
    { id: 'p1', name: 'One', root: '/tmp/one' },
    { id: 'p2', name: 'Two', root: '/tmp/two' }
  ];

  it('offers only the Project the URL scopes, and every Project without one', () => {
    expect(newSessionProjects('p2', projects).map((project) => project.id)).toEqual(['p2']);
    expect(newSessionProjects(null, projects)).toBe(projects);
  });
});
