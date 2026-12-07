import type { MclogsProblem } from './api';

export interface VersionHint { id: string; name: string; versions: string[] }
// mclo.gs returns prose, not project IDs. Only accept exact, unambiguous
// Fabric ID/name pairs from the same diagnostic entry and exact versions.
// All other messages are displayed as advice, never converted into actions.
export function versionHints(problems: MclogsProblem[]): VersionHint[] {
  const result: VersionHint[] = [];
  for (const problem of problems.slice(0, 50)) {
    const names = new Map<string, Set<string>>();
    for (const line of problem.lines.slice(0, 150)) {
      for (const match of line.matchAll(/\bmod\s+'([^'\n]{1,100})'\s+\(([a-z][a-z0-9_-]{1,63})\)/gi)) {
        const name = match[1].toLowerCase(), id = match[2];
        if (id !== id.toLowerCase()) continue;
        const ids = names.get(name) ?? new Set<string>(); ids.add(id); names.set(name, ids);
      }
    }
    for (const solution of problem.solutions.slice(0, 20)) {
      const match = /^Install the mod '([^'\n]{1,100})' with version ([^\n]{1,160})\.$/.exec(solution);
      if (!match) continue;
      const ids = names.get(match[1].toLowerCase());
      if (!ids || ids.size !== 1) continue;
      const versions = match[2].split(/(?:,\s*|\s+or\s+)/);
      if (!versions.length || versions.length > 8 || versions.some(v => !/^\d+(?:\.\d+){1,3}(?:-[a-zA-Z0-9.-]+)?(?:\+[a-zA-Z0-9.-]+)?$/.test(v))) continue;
      const id = [...ids][0];
      if (['java', 'minecraft', 'fabricloader', 'quilt_loader'].includes(id)) continue;
      result.push({ id, name: match[1], versions });
    }
  }
  return result.slice(0, 8);
}

export function matchesExactVersion(actual: string, expected: string): boolean {
  // Fabric ignores build metadata when comparing semantic versions. If the
  // recommendation names build metadata explicitly, require the full value.
  return expected.includes('+') ? actual === expected : actual.split('+')[0] === expected;
}

// Catalog labels are not the version inside fabric.mod.json. Use a loose token
// match only to prioritize downloads; the manifest is the sole evidence.
export function prioritizeCandidates<T extends { versionNumber: string }>(versions: T[], expected: string[], limit = 12): T[] {
  const mayMatch = (label: string) => expected.some(value => {
    const escaped = value.replaceAll('.', '[.]').replaceAll('+', '[+]');
    return new RegExp(`(?:^|[^0-9])${escaped}(?:$|[^0-9])`).test(label);
  });
  const likely = versions.filter(v => mayMatch(v.versionNumber));
  const rest = versions.filter(v => !mayMatch(v.versionNumber));
  return [...likely, ...rest].slice(0, limit);
}
