<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { LauncherSettings, NetworkInfo, PortProbeResult, ServerEntry, TunnelInfo } from '../lib/types';

  interface Props {
    lanIp: string;
    wanIp?: string | null;
    onNetworkUpdated?: (info: NetworkInfo) => void;
    onProbeUpdated?: (res: PortProbeResult) => void;
    servers: ServerEntry[];
    selectedServerId: number;
    selectedPort: number;
    settings: LauncherSettings;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { lanIp, wanIp = null, onNetworkUpdated, onProbeUpdated, servers, selectedServerId, selectedPort, settings, onToast }: Props = $props();

  let net = $state<NetworkInfo>({ lanIp: '127.0.0.1', wanIp: null, tunnels: [] });
  let probePort = $state(25565);
  let probeRes = $state<PortProbeResult | null>(null);
  let probing = $state(false);
  let fetchingWan = $state(false);
  let refreshingTunnels = $state(false);

  $effect(() => {
    const ip = lanIp;
    const wip = wanIp;
    untrack(() => {
      net = {
        ...net,
        lanIp: ip && net.lanIp === '127.0.0.1' ? ip : net.lanIp,
        wanIp: net.wanIp ?? wip,
      };
    });
  });

  let probeTarget = '';
  $effect(() => {
    const target = `${selectedServerId}:${selectedPort}`;
    if (target === probeTarget) return;
    probeTarget = target;
    probePort = selectedPort;
    probeRes = null;
  });

  onMount(() => {
    refreshTunnelsOnly();
    refreshNet();
    const onFocus = () => {
      refreshTunnelsOnly();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  });

  async function refreshTunnelsOnly() {
    refreshingTunnels = true;
    try {
      const tunnels: TunnelInfo[] = await api.detectTunnels();
      net = { ...net, tunnels };
      onNetworkUpdated?.(net);
    } catch {
      /* ignore */
    } finally {
      refreshingTunnels = false;
    }
  }

  async function refreshNet() {
    fetchingWan = true;
    try {
      net = await api.getNetworkInfo();
      onNetworkUpdated?.(net);
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      fetchingWan = false;
    }
  }

  async function runProbe() {
    if (probing || !Number.isInteger(probePort) || probePort < 1024 || probePort > 65535) return;
    const port = probePort, sid = selectedServerId;
    probing = true;
    try {
      const res = await api.probeServerPort(port, true);
      if (selectedServerId !== sid || port !== probePort) return;
      probeRes = res;
      if (probeRes.wanIp) {
        net = { ...net, wanIp: probeRes.wanIp };
        onNetworkUpdated?.(net);
      }
      onProbeUpdated?.(probeRes);
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      probing = false;
    }
  }

  async function copyInvite(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      onToast(`Приглашение скопировано: ${text}`, 'ok');
    } catch {
      onToast(text, 'info');
    }
  }

  async function openTunnelTarget(target: string) {
    try {
      await api.openExternalTarget(target);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }
</script>

<div class="view-scroll">
  <div class="grid2">
    <div class="card">
      <h3>
        <span>Сетевые адреса и приглашение друзей</span>
        <button type="button" class="btn-secondary mini" disabled={fetchingWan} onclick={refreshNet}>
          {fetchingWan ? 'Опрос...' : 'Определить WAN IP'}
        </button>
      </h3>

      <div class="kv">
        <span>Локальный IP (LAN)</span>
        <span>{net.lanIp || lanIp}</span>
      </div>
      <div class="kv">
        <span>Внешний IP (WAN)</span>
        <span>{net.wanIp || 'Нажмите «Определить WAN IP»'}</span>
      </div>
      <div class="kv" data-tip="Локальный HTTP-порт (127.0.0.1) для диагностики и связи с модом мониторинга">
        <span>Локальный IPC-порт мода</span>
        <span class="tnum">127.0.0.1:{settings.companionIpcPort}</span>
      </div>

      <h3 style="margin-top:16px">Адреса встроенных серверов</h3>
      {#if servers.length === 0}
        <div class="hint">Создайте сервер, чтобы получить готовые адреса для приглашения.</div>
      {:else}
        {#each servers as s (s.id)}
          <div class="inst-item">
            <div style="min-width:0">
              <div class="nm">{s.name} ({s.core} {s.mcVersion})</div>
              <div class="sz">
                LAN: {net.lanIp || lanIp}:{s.port}
                {#if net.wanIp}
                  • WAN: {net.wanIp}:{s.port}
                {/if}
              </div>
            </div>
            <div class="inst-actions">
              <button type="button" onclick={() => copyInvite(`${net.lanIp || lanIp}:${s.port}`)}>
                {@html ICONS.copy} LAN
              </button>
              {#if net.wanIp}
                <button type="button" onclick={() => copyInvite(`${net.wanIp}:${s.port}`)}>
                  {@html ICONS.copy} WAN
                </button>
              {/if}
            </div>
          </div>
        {/each}
      {/if}
    </div>

    <div class="card">
      <h3>
        <span>Проверка порта и туннели</span>
        <button type="button" class="btn-secondary mini" disabled={refreshingTunnels} onclick={refreshTunnelsOnly}>
          {refreshingTunnels ? 'Поиск...' : 'Обновить'}
        </button>
      </h3>

      <div style="display:flex;gap:8px;align-items:end;margin-bottom:12px">
        <div class="field" style="flex:1;margin-bottom:0">
          <label for="prPort">Порт Minecraft для проверки</label>
          <input id="prPort" class="inp mono" type="number" min="1024" max="65535" bind:value={probePort} />
        </div>
        <button type="button" class="btn-primary" disabled={probing || !Number.isInteger(probePort) || probePort < 1024 || probePort > 65535} data-tip="Проверяет, отвечает ли сервер по TCP и свободен ли порт UDP" onclick={runProbe}>
          {probing ? 'Проверка...' : 'Проверить порт'}
        </button>
      </div>

      {#if probeRes}
        <div class="card" style="background:var(--bg-input);margin-bottom:14px">
          <div class="kv">
            <span>Локальный порт {probeRes.port}</span>
            <span style="color:{probeRes.tcpListening ? 'var(--semantic-success)' : 'var(--accent-primary)'}">
              {probeRes.tcpListening ? 'TCP слушает (сервер активен)' : 'TCP не занят'}
            </span>
          </div>
          <div class="kv">
            <span>UDP 0.0.0.0:{probeRes.port}</span>
            <span>{probeRes.udpFree ? 'Свободен для Voice/Query' : 'Используется'}</span>
          </div>
          {#if probeRes.tcpListening}
            <div class="kv">
              <span>UPnP (роутер)</span>
              <span style="color:{probeRes.upnpOk ? 'var(--semantic-success)' : 'var(--text-muted)'}">
                {probeRes.upnpOk ? 'Проброшен автоматически' : 'Не отвечает (нужен ручной проброс или VPN)'}
              </span>
            </div>
            <div class="kv">
              <span>Доступ снаружи (WAN)</span>
              <span
                style="color:{probeRes.wanOpen === true ? 'var(--semantic-success)' : probeRes.wanOpen === false ? 'var(--accent-primary)' : 'var(--text-muted)'}"
              >
                {probeRes.wanOpen === true
                  ? 'Открыт из интернета'
                  : probeRes.wanOpen === false
                    ? 'Закрыт снаружи (NAT / нужен Radmin VPN или Playit)'
                    : 'Не удалось проверить'}
              </span>
            </div>
          {/if}
        </div>
      {/if}

      {#if (net.tunnels ?? []).length === 0}
        <div class="hint">Нажмите «Определить WAN IP», чтобы просканировать локальные туннели.</div>
      {:else}
        {#each net.tunnels ?? [] as t (t.id)}
          <div class="inst-item">
            <div style="min-width:0">
              <div class="nm" style="display:flex;align-items:center;gap:6px">
                <span>{t.name}</span>
                <span class="badge" class:on={t.running} class:warn={t.installed && !t.running} class:off={!t.installed}>
                  {t.running ? 'Запущен' : t.installed ? 'Установлен' : 'Не найден'}
                </span>
              </div>
              <div class="sz">
                {t.address ? `VPN IP: ${t.address}` : t.hint}
              </div>
            </div>
            <div class="inst-actions">
              {#if t.address}
                <button type="button" onclick={() => copyInvite(`${t.address}:${probePort}`)}>
                  {@html ICONS.copy} IP
                </button>
              {/if}
              {#if t.execPath}
                <button type="button" onclick={() => t.execPath && openTunnelTarget(t.execPath)}>
                  Открыть
                </button>
              {:else}
                <button type="button" onclick={() => openTunnelTarget(t.downloadUrl)}>
                  Скачать
                </button>
              {/if}
            </div>
          </div>
        {/each}
      {/if}
    </div>
  </div>
</div>
