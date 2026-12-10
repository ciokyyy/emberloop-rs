import type { BuildSummary } from './api/types';

export function pollBuilds(
  load: () => Promise<BuildSummary[]>,
  apply: (builds: Map<string, BuildSummary>) => void
): () => void {
  const refresh = () => {
    if (document.visibilityState !== 'visible') return;
    load()
      .then((list) => apply(new Map(list.map((build) => [build.sessionId, build]))))
      .catch(() => {
      });
  };
  refresh();
  const timer = setInterval(refresh, 5000);
  document.addEventListener('visibilitychange', refresh);
  return () => {
    clearInterval(timer);
    document.removeEventListener('visibilitychange', refresh);
  };
}
