/** The import job table the library list shows, fed by the server's event stream. */
import { api, type WsEvent } from './api';
import { isFinished, reduceJobs, seedJobs, type Jobs } from './importer';

export const importState = $state<{ jobs: Jobs; dismissed: number[] }>({ jobs: {}, dismissed: [] });

/** Fold in an `import.*` event (other events are ignored). */
export function applyImportEvent(e: WsEvent): void {
  importState.jobs = reduceJobs(importState.jobs, e);
}

/** Jobs the server already knows (running before this page opened); live events win over the list. */
export async function loadImportJobs(): Promise<void> {
  try {
    const { jobs } = await api.importJobs();
    importState.jobs = { ...seedJobs(jobs), ...importState.jobs };
  } catch { /* the list is a convenience; events still arrive */ }
}

export function dismissJob(id: number): void {
  if (!importState.dismissed.includes(id)) importState.dismissed = [...importState.dismissed, id];
}

export const hasActiveJobs = (): boolean => Object.values(importState.jobs).some((j) => !isFinished(j));
