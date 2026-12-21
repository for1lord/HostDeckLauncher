<script lang="ts">
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import { serverInvites } from '../lib/serverInvites';
  import type { NetworkInfo, PortProbeResult, ServerEntry } from '../lib/types';

  interface Props {
    server: ServerEntry;
    network: NetworkInfo;
    wanOpen: boolean | null;
    refreshingNetwork: boolean;
    onRefreshNetwork: () => void;
    onProbeUpdated: (serverId: number, res: PortProbeResult) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { server, network, wanOpen, refreshingNetwork, onRefreshNetwork, onProbeUpdated, onToast }: Props = $props();
  let invites = $derived(serverInvites(server.port, network, wanOpen));
  let probePort = $state(25565);
  let probeRes = $state<PortProbeResult | null>(null);
  let probing = $state(false);

  let probeRevision = 0;
  let serverId = $derived(server.id);
  let serverPort = $derived(server.port);
  $effect(() => {
    void serverId;
    probePort = serverPort;
    probeRes = null;
    probing = false;
    return () => { probeRevision++; };
  });

  async function runProbe() {
    if (probing || !Number.isInteger(probePort) || probePort < 1024 || probePort > 65535) return;
    const port = probePort, sid = server.id, revision = probeRevision;
    probing = true;
    try {
      const res = await api.probeServerPort(port, true);
      if (revision !== probeRevision || port !== probePort) return;
      probeRes = res;
      onProbeUpdated(sid, res);
    } catch (e) {
      if (revision === probeRevision) onToast(String(e), 'err');
    } finally {
      if (revision === probeRevision) probing = false;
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
      <header class="card-header">
        <h3 data-tip="LAN подходит для локальной сети; для VPN друзьям понадобится тот же туннель.">Приглашение на «{server.name}»</h3>
        <button type="button" class="btn-secondary mini" disabled={refreshingNetwork} onclick={onRefreshNetwork} aria-busy={refreshingNetwork}>
          {refreshingNetwork ? 'Обновление...' : 'Обновить сеть'}
        </button>
      </header>
      {#each invites as item, index (item.address)}
        <div class="inst-item">
          <div style="min-width:0;flex:1">
            <div class="nm">{item.label}{index === 0 ? ' · рекомендуемый' : ''}</div>
            <div class="sz mono">{item.address}</div>
            {#if item.note}<div class="hint">{item.note}</div>{/if}
          </div>
          <button type="button" class="btn-secondary mini" aria-label={`Скопировать адрес ${item.label}`} onclick={() => copyInvite(item.address)}>
            {@html ICONS.copy} Копировать
          </button>
        </div>
      {/each}
    </div>

    <div class="card">
      <h3>Проверка порта и туннели</h3>
      <div style="display:flex;gap:8px;align-items:end;margin-bottom:12px">
        <div class="field" style="flex:1;margin-bottom:0">
          <label for="prPort">Порт Minecraft для проверки</label>
          <input id="prPort" class="inp mono" type="number" min="1024" max="65535" bind:value={probePort} />
        </div>
        <button type="button" class="btn-primary" disabled={probing || !Number.isInteger(probePort) || probePort < 1024 || probePort > 65535} data-tip="Проверяет, отвечает ли сервер по TCP и свободен ли порт UDP" onclick={runProbe} aria-busy={probing}>
          {probing ? 'Проверка...' : 'Проверить порт'}
        </button>
      </div>

      {#if probeRes && probeRes.port === probePort}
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

      {#if (network.tunnels ?? []).length === 0}
        <div class="hint">Туннели не найдены. После запуска VPN нажмите «Обновить сеть».</div>
      {:else}
        {#each network.tunnels ?? [] as t (t.id)}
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
