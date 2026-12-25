<script lang="ts">
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { Account, DeviceCodePrompt } from '../lib/types';

  interface Props {
    accounts: Account[];
    focusCreateTick?: number;
    customMsClientId: string;
    onUpdateAccounts: (accs: Account[]) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { accounts, focusCreateTick = 0, customMsClientId, onUpdateAccounts, onToast }: Props = $props();

  let lastFocusRequest = 0;
  $effect(() => {
    const request = focusCreateTick;
    if (request <= lastFocusRequest) return;
    lastFocusRequest = request;
    requestAnimationFrame(() => document.getElementById('offNick')?.focus());
  });

  let offlineNick = $state('');
  let msLoggingIn = $state(false);
  let devicePrompt = $state<DeviceCodePrompt | null>(null);
  let skinVariant = $state<'classic' | 'slim'>('classic');
  let skinCanvas = $state<HTMLCanvasElement | null>(null);
  let fileInput = $state<HTMLInputElement | null>(null);

  let activeAcc = $derived(accounts.find((a) => a.active) ?? accounts[0] ?? null);

  $effect(() => {
    if (activeAcc?.skinVariant === 'slim' || activeAcc?.skinVariant === 'classic') {
      skinVariant = activeAcc.skinVariant;
    }
  });

  // Render crisp 2D Minecraft avatar preview on canvas
  $effect(() => {
    const canvas = skinCanvas;
    const acc = activeAcc;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, canvas.width, canvas.height);

    const drawPlaceholder = () => {
      ctx.fillStyle = '#141517';
      ctx.fillRect(0, 0, 128, 128);
      // Steve-style pixel head preview
      ctx.fillStyle = '#c89b72';
      ctx.fillRect(24, 24, 80, 80);
      ctx.fillStyle = '#472c1a';
      ctx.fillRect(24, 24, 80, 22);
      ctx.fillRect(24, 46, 12, 14);
      ctx.fillRect(92, 46, 12, 14);
      ctx.fillStyle = '#ffffff';
      ctx.fillRect(36, 58, 18, 10);
      ctx.fillRect(74, 58, 18, 10);
      ctx.fillStyle = '#464196';
      ctx.fillRect(42, 58, 10, 10);
      ctx.fillRect(76, 58, 10, 10);
      ctx.fillStyle = '#8b573c';
      ctx.fillRect(54, 72, 20, 10);
      ctx.fillStyle = '#5c3321';
      ctx.fillRect(46, 86, 36, 10);
    };

    if (!acc?.skinUrl) {
      drawPlaceholder();
      return;
    }
    const img = new Image();
    img.onload = () => {
      ctx.clearRect(0, 0, 128, 128);
      ctx.drawImage(img, 8, 8, 8, 8, 16, 16, 96, 96);
      ctx.drawImage(img, 40, 8, 8, 8, 12, 12, 104, 104);
    };
    img.onerror = drawPlaceholder;
    img.src = acc.skinUrl.replace(/^http:\/\//i, 'https://');
    return () => { img.onload = null; img.onerror = null; };
  });

  async function addOffline(e: SubmitEvent) {
    e.preventDefault();
    try {
      const list = await api.loginOffline(offlineNick);
      onUpdateAccounts(list);
      offlineNick = '';
      onToast('Оффлайн-профиль создан', 'ok');
    } catch (err) {
      onToast(String(err), 'err');
    }
  }

  async function loginMs() {
    msLoggingIn = true;
    try {
      const list = await api.loginMicrosoftWebview();
      onUpdateAccounts(list);
      onToast('Microsoft-аккаунт подключён', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      msLoggingIn = false;
    }
  }

  async function startDeviceFlow() {
    try {
      devicePrompt = await api.startMsDeviceCode();
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function pollDeviceFlow() {
    if (!devicePrompt) return;
    try {
      const list = await api.pollMsDeviceCode(devicePrompt.deviceCode);
      onUpdateAccounts(list);
      devicePrompt = null;
      onToast('Device Code авторизация завершена', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function selectAcc(id: string) {
    try {
      onUpdateAccounts(await api.selectAccount(id));
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function refreshAcc(id: string) {
    try {
      onUpdateAccounts(await api.refreshAccount(id));
      onToast('Токен и профиль обновлены', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function removeAcc(id: string) {
    try {
      onUpdateAccounts(await api.deleteAccount(id));
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  function onSkinFile(ev: Event) {
    const input = ev.currentTarget as HTMLInputElement;
    const f = input.files?.[0];
    if (!f || activeAcc?.kind !== 'microsoft') return;
    const id = activeAcc.id, variant = skinVariant;
    const reader = new FileReader();
    reader.onload = async () => {
      try {
        const res = String(reader.result || '');
        const list = await api.uploadSkinBase64(id, res, variant);
        onUpdateAccounts(list);
        onToast('Скин загружен в Mojang Profile API', 'ok');
      } catch (e) {
        onToast(String(e), 'err');
      } finally {
        input.value = '';
      }
    };
    reader.readAsDataURL(f);
  }
</script>

<div class="view-scroll">
  <div class="grid2">
    <div class="card">
      <h3>Добавить профиль игрока</h3>

      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px">
        <button
          type="button"
          class="btn-primary"
          disabled={msLoggingIn}
          data-tip="Официальный вход Microsoft в отдельном изолированном окне (нужна лицензия Java Edition)"
          onclick={loginMs}
          aria-busy={msLoggingIn}
        >
          {msLoggingIn ? 'Ожидание входа...' : 'Войти через Microsoft (WebView)'}
        </button>
        {#if customMsClientId.trim()}
          <button
            type="button"
            class="btn-secondary"
            data-tip="Альтернативный вход по одноразовому коду устройства в браузере через ваш Azure Client ID"
            onclick={startDeviceFlow}
          >
            Azure Device Code
          </button>
        {/if}
      </div>

      {#if devicePrompt}
        <div class="card" style="background:var(--bg-input);margin-bottom:14px">
          <div class="kv">
            <span>Страница входа</span>
            <span>{devicePrompt.verificationUri}</span>
          </div>
          <div class="kv">
            <span>Код устройства</span>
            <span style="color:var(--accent-primary);font-weight:800">{devicePrompt.userCode}</span>
          </div>
          <div style="display:flex;gap:8px;margin-top:10px">
            <button type="button" class="btn-primary" style="height:30px;font-size:11.5px" onclick={pollDeviceFlow}>
              Проверить подтверждение
            </button>
            <button type="button" class="btn-secondary mini" onclick={() => (devicePrompt = null)}>
              Отмена
            </button>
          </div>
        </div>
      {/if}

      <form onsubmit={addOffline} style="display:flex;gap:8px;align-items:end">
        <div class="field" style="flex:1;margin-bottom:0" data-tip="Локальный ник с постоянным UUIDv3 для LAN-игры и серверов без online-mode">
          <label for="offNick">Оффлайн-профиль (без лицензии / локальный LAN)</label>
          <input id="offNick" class="inp" placeholder="StevePlayer" required maxlength="16" pattern="[A-Za-z0-9_]+" data-tip="1–16 латинских букв, цифр или _" bind:value={offlineNick} />
        </div>
        <button type="submit" class="btn-secondary">Создать</button>
      </form>

      <h3 style="margin-top:18px">Сохранённые аккаунты ({accounts.length})</h3>
      {#if accounts.length === 0}
        <div class="hint">Нет аккаунтов. Добавьте оффлайн-ник или лицензионный Microsoft аккаунт.</div>
      {:else}
        {#each accounts as acc (acc.id)}
          <div class="inst-item">
            <div style="min-width:0">
              <div class="nm">
                {acc.username}
                {#if acc.active}
                  <span style="color:var(--accent-primary);font-size:11px;margin-left:6px">АКТИВЕН</span>
                {/if}
              </div>
              <div class="sz">
                {acc.kind === 'microsoft' ? 'Microsoft MSA' : 'Offline UUIDv3'} • {acc.uuid.slice(0, 12)}...
              </div>
            </div>
            <div class="inst-actions">
              {#if !acc.active}
                <button type="button" onclick={() => selectAcc(acc.id)}>Выбрать</button>
              {/if}
              {#if acc.kind === 'microsoft'}
                <button type="button" onclick={() => refreshAcc(acc.id)}>Обновить</button>
              {/if}
              <button type="button" onclick={() => removeAcc(acc.id)}>Удалить</button>
            </div>
          </div>
        {/each}
      {/if}
    </div>

    <div class="card">
      <h3>Скин активного профиля</h3>
      {#if !activeAcc}
        <div class="hint">Сначала выберите аккаунт.</div>
      {:else}
        <div style="display:flex;gap:16px;align-items:center;margin-bottom:14px">
          <canvas
            bind:this={skinCanvas}
            width="128"
            height="128"
            style="width:112px;height:112px;border-radius:12px;border:1px solid var(--border-strong);background:var(--bg-input);image-rendering:pixelated"
          ></canvas>
          <div>
            <div style="font-size:16px;font-weight:800;color:var(--text-primary)">{activeAcc.username}</div>
            <div class="hint" style="margin-top:3px">Модель рук: {activeAcc.skinVariant}</div>
            <div class="hint">Тип: {activeAcc.kind === 'microsoft' ? 'Лицензия Mojang' : 'Оффлайн (стандартный скин)'}</div>
          </div>
        </div>

        <div class="field">
          <label for="skinVar">Модель скина</label>
          <div id="skinVar" class="seg">
            <button type="button" class:active={skinVariant === 'classic'} data-tip="Стандартная ширина рук скина (4 пикселя)" onclick={() => (skinVariant = 'classic')}>
              Classic (Steve)
            </button>
            <button type="button" class:active={skinVariant === 'slim'} data-tip="Тонкие руки скина (3 пикселя)" onclick={() => (skinVariant = 'slim')}>
              Slim (Alex)
            </button>
          </div>
        </div>

        <input
          bind:this={fileInput}
          type="file"
          accept="image/png"
          style="display:none"
          onchange={onSkinFile}
        />
        <button
          type="button"
          class="btn-secondary"
          disabled={activeAcc.kind !== 'microsoft'}
          onclick={() => fileInput?.click()}
        >
          {@html ICONS.upload}
          <span>Загрузить PNG скин (64×64)</span>
        </button>
        {#if activeAcc.kind !== 'microsoft'}
          <p class="hint" style="margin-top:8px">
            Оффлайн-профили используют локальный ник и детерминированный UUIDv3; смена скина в облаке Mojang доступна для Microsoft-аккаунтов.
          </p>
        {/if}
      {/if}
    </div>
  </div>
</div>
