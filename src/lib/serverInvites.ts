import type { NetworkInfo } from './types';

/** The same preferred address is shown in the profile, its friend pack and the server's Network tab. */
export function serverInvites(port: number, network: NetworkInfo, wanOpen: boolean | null) {
  const invite = (label: string, host: string, note = '') => ({
    label, address: `${host}:${port}`, note,
  });
  const lan = invite('LAN', network.lanIp);
  const wan = network.wanIp ? invite('WAN', network.wanIp,
    wanOpen === false ? 'Порт закрыт' : wanOpen === true ? 'Порт открыт' : 'Доступ извне не проверен') : null;
  const tunnels = (running: boolean) => (network.tunnels ?? []).flatMap((t) =>
    t.address && t.running === running ? [invite(t.name, t.address, running ? '' : 'Туннель остановлен')] : []);
  // Never recommend a known-closed WAN address over a VPN or the local network.
  const candidates = [
    wanOpen === true ? wan : null, ...tunnels(true), wanOpen === null ? wan : null,
    lan, wanOpen === false ? wan : null, ...tunnels(false),
  ];
  const seen = new Set<string>();
  return candidates.filter((a): a is typeof lan => {
    if (!a || seen.has(a.address)) return false;
    seen.add(a.address);
    return true;
  });
}
