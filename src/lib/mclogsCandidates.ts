import type { MclogsProblem } from './api';

export interface VersionHint { id: string; name: string; versions: string[] }
// mclo.gs returns prose, not project IDs. Only accept exact, unambiguous
// Fabric ID/name pairs from the same diagnostic entry and supported constraints.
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
      const versions = splitRequirements(match[2]);
      if (!versions.length || versions.length > 8 || versions.some(v => !validRequirement(v))) continue;
      const id = [...ids][0];
      if (['java', 'minecraft', 'fabricloader', 'quilt_loader'].includes(id)) continue;
      result.push({ id, name: match[1], versions });
    }
  }
  return result.slice(0, 8);
}

// mclo.gs renders comma-separated bounds as an intersection, while an
// exact-version list is a choice. Unsupported predicates fail closed.
function splitRequirements(text: string): string[] {
  if (/[<>]/.test(text)) return text.split(/\s+or\s+/).map(s => s.trim());
  return text.split(/(?:,\s*|\s+or\s+)/).map(s => s.trim());
}
const exact = /^\d+(?:\.\d+){0,3}(?:-[a-zA-Z0-9.-]+)?(?:\+[a-zA-Z0-9.-]+)?$/;
const bound = /^(>=|<=|>|<)(\d+(?:\.\d+){0,3})$/;
const wildcard = /^\d+(?:\.\d+){0,2}\.x$/;
function validRequirement(value: string): boolean {
  if (exact.test(value) || wildcard.test(value)) return true;
  const parts = value.split(',').map(s => s.trim());
  return parts.length > 0 && parts.length <= 2 && parts.every(s => bound.test(s));
}
function numbers(version: string): number[] | null {
  if (!/^\d+(?:\.\d+){0,3}$/.test(version)) return null;
  const values = version.split('.').map(Number);
  return values.every(n => Number.isSafeInteger(n) && n >= 0) ? values : null;
}
function compare(a: number[], b: number[]): number {
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const d = (a[i] ?? 0) - (b[i] ?? 0);
    if (d) return d < 0 ? -1 : 1;
  }
  return 0;
}
export function matchesExactVersion(actual: string, expected: string): boolean {
  if (exact.test(expected)) {
    if (expected.includes('+')) return actual === expected;
    const clean = actual.split('+')[0];
    if (clean === expected) return true;
    const left = numbers(clean), right = numbers(expected);
    return !!left && !!right && compare(left, right) === 0;
  }
  // Comparisons and wildcards require plain numeric releases. Never infer the
  // ordering of a prerelease or an opaque mod version.
  const clean = actual.split('+')[0], actualNumbers = numbers(clean);
  if (!actualNumbers || !validRequirement(expected)) return false;
  if (wildcard.test(expected)) {
    const prefix = expected.slice(0, -2).split('.').map(Number);
    return prefix.every((n, i) => Number.isSafeInteger(n) && actualNumbers[i] === n);
  }
  return expected.split(',').every(part => {
    const parsed = bound.exec(part.trim());
    const value = parsed && numbers(parsed[2]);
    if (!parsed || !value) return false;
    const order = compare(actualNumbers, value);
    return parsed[1] === '>=' ? order >= 0 : parsed[1] === '<=' ? order <= 0 : parsed[1] === '>' ? order > 0 : order < 0;
  });
}

// Catalog labels are not the version inside fabric.mod.json. Use a loose token
// match only to prioritize downloads; the manifest is the sole evidence.
export function prioritizeCandidates<T extends { versionNumber: string }>(versions: T[], expected: string[], limit = 12): T[] {
  const mayMatch = (label: string) => expected.some(value => {
    if (!exact.test(value)) return false;
    const escaped = value.replaceAll('.', '[.]').replaceAll('+', '[+]');
    return new RegExp(`(?:^|[^0-9])${escaped}(?:$|[^0-9])`).test(label);
  });
  const likely = versions.filter(v => mayMatch(v.versionNumber));
  const rest = versions.filter(v => !mayMatch(v.versionNumber));
  return [...likely, ...rest].slice(0, limit);
}
