<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { LauncherSettings, NetworkInfo, PortProbeResult, ServerEntry } from '../lib/types';

  interface Props {
    lanIp: string;
    servers: ServerEntry[];
    settings: LauncherSettings;
    onSaveSettings: (s: LauncherSettings) => Promise<void>;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { lanIp, servers, settings, onSaveSettings, onToast }: Props = $props();

  let net = $state<NetworkInfo>({ lanIp: '127.0.0.1', wanIp: null });
  let probePort = $state(25565);
  let probeRes = $state<PortProbeResult | null>(null);
  let probing = $state(false);
  let fetchingWan = $state(false);

  $effect(() => {
    const ip = lanIp;
    untrack(() => {
      if (ip && net.lanIp === '127.0.0.1') {
        net = { ...net, lanIp: ip };
      }
    });
  });

  $effect(() => {
    const srvs = servers;
    untrack(() => {
      if (srvs.length > 0 && probePort === 25565) {
        probePort = srvs[0].port;
      }
    });
  });

  async function refreshNet() {
    fetchingWan = true;
    try {
      net = await api.getNetworkInfo();
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      fetchingWan = false;
    }
  }

  async function runProbe() {
    probing = true;
    try {
      probeRes = await api.probeServerPort(probePort);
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

  async function toggleFlag(key: 'playitEnabled' | 'zerotierEnabled') {
    await onSaveSettings({ ...settings, [key]: !settings[key] });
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
      <h3>Проверка порта и туннели</h3>

      <div style="display:flex;gap:8px;align-items:end;margin-bottom:12px">
        <div class="field" style="flex:1;margin-bottom:0">
          <label for="prPort">Порт Minecraft для проверки</label>
          <input id="prPort" class="inp mono" type="number" min="1024" max="65535" bind:value={probePort} />
        </div>
        <button type="button" class="btn-primary" disabled={probing} data-tip="Проверяет, отвечает ли сервер по TCP и свободен ли порт UDP" onclick={runProbe}>
          {probing ? 'Проверка...' : 'Проверить порт'}
        </button>
      </div>

      {#if probeRes}
        <div class="card" style="background:var(--bg-input);margin-bottom:14px">
          <div class="kv">
            <span>Порт {probeRes.port}</span>
            <span style="color:{probeRes.tcpListening ? 'var(--semantic-success)' : 'var(--accent-primary)'}">
              {probeRes.tcpListening ? 'TCP слушает (сервер активен)' : 'TCP не занят'}
            </span>
          </div>
          <div class="kv">
            <span>UDP 0.0.0.0:{probeRes.port}</span>
            <span>{probeRes.udpFree ? 'Свободен для Voice/Query' : 'Используется'}</span>
          </div>
        </div>
      {/if}

      <div class="switch-row" data-tip="Туннель для игры с друзьями без белого IP и проброса портов на роутере">
        <div>
          <div class="sw-label">Интеграция Playit.gg</div>
          <div class="sw-hint">Игра с друзьями без белого IP и проброса портов на роутере</div>
        </div>
        <button
          type="button"
          aria-label="Playit.gg"
          class="switch"
          class:on={settings.playitEnabled}
          onclick={() => toggleFlag('playitEnabled')}
        ></button>
      </div>

      <div class="switch-row" data-tip="Виртуальная локальная сеть (VPN LAN) для прямого подключения друзей">
        <div>
          <div class="sw-label">Интеграция ZeroTier</div>
          <div class="sw-hint">Виртуальная локальная сеть (VPN LAN) с минимальной задержкой</div>
        </div>
        <button
          type="button"
          aria-label="ZeroTier"
          class="switch"
          class:on={settings.zerotierEnabled}
          onclick={() => toggleFlag('zerotierEnabled')}
        ></button>
      </div>
    </div>
  </div>
</div>
