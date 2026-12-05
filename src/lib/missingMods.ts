export interface MissingMod { id: string; reasons: string[] }
export interface RepairTarget { id: number; name: string; loader: string; mcVersion: string }
export interface ModRepair { target: RepairTarget; missing: MissingMod }
export interface RepairActions {
  search: (request: ModRepair) => void;
  install: (request: ModRepair, file: File) => void;
}

// Loader IDs, not project names or URLs. Even HARD_DEP_NO_CANDIDATE can mean
// the installed version is unsuitable. Require an explicit missing record.
const id = '[a-z][a-z0-9_-]{1,63}';
const fabric = new RegExp(String.raw`^(?:-\s*)?Mod '(?<by>.{1,128})' \(${id}\) \S+ requires (?<version>.{1,160}?) of (?:mod )?(?:'[^']+' \((?<namedId>${id})\)|(?<id>${id})), which is missing!$`);
const forge = new RegExp(String.raw`^Mod ID: '(?<id>${id})', Requested by: '(?<by>${id})', Expected range: '(?<version>[^']{1,128})', Actual version: '\[MISSING\]'$`);
const platform = new Set(['minecraft', 'java', 'fabricloader', 'quilt_loader', 'forge', 'neoforge']);

function versionText(raw: string) {
  if (raw === 'any version' || raw === '*') return 'любая версия';
  return raw
    .replace(/any version between (\S+) \((inclusive|exclusive)\) and (\S+) \((inclusive|exclusive)\)/g,
      (_, lo, left, hi, right) => `${left === 'inclusive' ? '≥' : '>'} ${lo}, ${right === 'inclusive' ? '≤' : '<'} ${hi}`)
    .replace(/any version after /g, 'новее ').replace(/any version before /g, 'ниже ')
    .replace(/any (\S+) version/g, 'любая версия $1').replace(/\bversion /g, 'версия ')
    .replace(/ or later/g, ' или новее').replace(/ or earlier/g, ' или старее').replace(/ or /g, ' или ');
}

export function missingMods(logs: string): MissingMod[] {
  const found = new Map<string, Set<string>>();
  for (const raw of logs.split('\n')) {
    if (raw.length > 2400) continue;
    const line = raw.replace(/\x1b\[[0-9;]*m/g, '').trim();
    const record = (fabric.exec(line) ?? forge.exec(line))?.groups;
    if (!record) continue;
    const required = record.namedId || record.id;
    if (platform.has(required)) continue;
    const reasons = found.get(required) ?? new Set<string>();
    reasons.add(`${record.by} · ${versionText(record.version)}`);
    found.set(required, reasons);
  }
  return Array.from(found, ([id, reasons]) => ({ id, reasons: [...reasons] }));
}
