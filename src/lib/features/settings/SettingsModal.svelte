<script lang="ts">
  import { getSettings, saveSettings } from '#lib/api/settings.ts';
  import { isMobile } from '#lib/api/crawl.ts';
  import { testAlertNotification } from '#lib/api/alerts.ts';
  import { cleanupOrphans } from '#lib/api/snapshots.ts';
  import {
    getStorageUsage,
    clearScreenshots as clearScreenshotsApi,
    clearCaches as clearCachesApi,
    vacuumDatabase as vacuumDatabaseApi,
  } from '#lib/api/maintenance.ts';
  import { toast } from 'svelte-sonner';
  import type { SettingsMap, StorageUsage } from '#lib/api/types.ts';
  import { setLocale, getLocale, type Locale } from '#lib/paraglide/runtime.js';
  import { m } from '#lib/paraglide/messages.js';
  import { applyTheme as applyAppTheme, applyDensity as applyAppDensity } from '#lib/theme.js';
  import * as Dialog from '#lib/components/ui/dialog/index.js';
  import * as Select from '#lib/components/ui/select/index.js';
  import { Label } from '#lib/components/ui/label/index.js';
  import { Input } from '#lib/components/ui/input/index.js';
  import { Checkbox } from '#lib/components/ui/checkbox/index.js';
  import { Button, buttonVariants } from '#lib/components/ui/button/index.js';
  import { Separator } from '#lib/components/ui/separator/index.js';
  import { checkForUpdates, downloadAndInstall, relaunchApp } from '#lib/updater.ts';
  import type { UpdaterStatus } from '#lib/updater.ts';

  let {
    open = $bindable(false),
    onsave,
  }: {
    open: boolean;
    onsave?: (settings: Record<string, string>) => void;
  } = $props();

  let language = $state(getLocale());
  let theme = $state('system');
  let density = $state('comfortable');
  let pageSize = $state('50');
  let maxDepth = $state('10');
  let respectRobots = $state(true);
  let checkSitemap = $state(true);
  let checkSemantics = $state(true);
  let maxCrawlTime = $state('3600');
  let notificationsEnabled = $state(true);
  let minimizeToTray = $state(true);
  let mobileDevice = $state(false);
  let pagespeedKeySet = $state(false);
  let pagespeedApiKey = $state('');
  let pagespeedRemoveKey = $state(false);
  let aiEnabled = $state(false);
  let aiKeySet = $state(false);
  let aiApiKey = $state('');
  let aiRemoveKey = $state(false);
  let aiBaseUrl = $state('https://api.openai.com/v1');
  let aiModel = $state('gpt-4o-mini');
  let telegramBotToken = $state('');
  let telegramTokenSet = $state(false);
  let telegramRemoveToken = $state(false);
  let telegramChatId = $state('');
  let telegramChatIdSet = $state(false);
  let telegramRemoveChatId = $state(false);
  let testingAlert = $state(false);
  let testAlertMessage = $state<string | null>(null);
  let saving = $state(false);
  let cleaningOrphans = $state(false);
  let cleanupResult = $state<string | null>(null);
  let storage = $state<StorageUsage | null>(null);
  let loadingStorage = $state(false);
  let storageAction = $state<'screenshots' | 'caches' | 'vacuum' | null>(null);
  let storageSeq = 0;
  let agencyName = $state('');
  let agencyColor = $state('#2563eb');
  let agencyLogo = $state('');
  let agencyLogoRemove = $state(false);

  async function runCleanupOrphans() {
    cleaningOrphans = true;
    cleanupResult = null;
    try {
      const report = await cleanupOrphans();
      const total = Object.values(report).reduce((a, b) => a + b, 0);
      cleanupResult =
        total === 0
          ? m['settings.maintenance_clean_none']()
          : m['settings.maintenance_cleaned']({ count: total.toString() });
    } catch (e) {
      toast.error(String(e));
    } finally {
      cleaningOrphans = false;
    }
  }

  function formatBytes(bytes: number): string {
    if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB'];
    const exp = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
    const value = bytes / Math.pow(1024, exp);
    return `${value >= 10 || exp === 0 ? Math.round(value) : value.toFixed(1)} ${units[exp]}`;
  }

  async function loadStorageUsage() {
    const seq = ++storageSeq;
    loadingStorage = true;
    try {
      const usage = await getStorageUsage();
      if (seq === storageSeq) storage = usage;
    } catch (e) {
      if (seq === storageSeq) toast.error(String(e));
    } finally {
      if (seq === storageSeq) loadingStorage = false;
    }
  }

  async function removeScreenshots() {
    if (storageAction) return;
    storageAction = 'screenshots';
    try {
      const cleared = await clearScreenshotsApi();
      toast.success(m['settings.storage_screenshots_cleared']({ count: cleared.toLocaleString() }));
      await loadStorageUsage();
    } catch (e) {
      toast.error(String(e));
    } finally {
      storageAction = null;
    }
  }

  async function runClearCaches() {
    if (storageAction) return;
    storageAction = 'caches';
    try {
      const report = await clearCachesApi();
      const total = report.results_cache_entries + report.pagespeed_entries + report.crux_entries;
      toast.success(m['settings.storage_caches_cleared']({ count: total.toLocaleString() }));
      await loadStorageUsage();
    } catch (e) {
      toast.error(String(e));
    } finally {
      storageAction = null;
    }
  }

  async function compactDatabase() {
    if (storageAction) return;
    storageAction = 'vacuum';
    try {
      const freed = await vacuumDatabaseApi();
      toast.success(m['settings.storage_vacuum_done']({ size: formatBytes(freed) }));
      await loadStorageUsage();
    } catch (e) {
      toast.error(String(e));
    } finally {
      storageAction = null;
    }
  }
  let updaterStatus: UpdaterStatus = $state('idle');
  let updaterVersion: string | null = $state(null);
  let updaterError: string | null = $state(null);
  let updaterProgress = $state(0);

  function onAgencyLogoFile(event: Event) {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    if (file.size > 200 * 1024) {
      toast.error(m['settings.brand_logo_too_big']());
      input.value = '';
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      agencyLogo = String(reader.result ?? '');
      agencyLogoRemove = false;
    };
    reader.readAsDataURL(file);
  }

  $effect(() => {
    if (open) {
      loadSettings();
      loadStorageUsage();
      isMobile()
        .then((value) => (mobileDevice = value))
        .catch(() => {
          // Assume desktop when the platform probe is unavailable.
        });
    }
  });

  async function loadSettings() {
    try {
      const settings = await getSettings();
      if (settings.language) language = settings.language as Locale;
      if (settings.theme) theme = settings.theme;
      if (settings.density) density = settings.density;
      if (settings.page_size) pageSize = settings.page_size;
      if (settings.max_depth) maxDepth = settings.max_depth;
      if (settings.respect_robots) respectRobots = settings.respect_robots === 'true';
      if (settings.check_sitemap) checkSitemap = settings.check_sitemap === 'true';
      if (settings.check_semantics) checkSemantics = settings.check_semantics === 'true';
      if (settings.max_crawl_time) maxCrawlTime = settings.max_crawl_time;
      if (settings.notifications_enabled !== undefined)
        notificationsEnabled = settings.notifications_enabled === 'true';
      if (settings.minimize_to_tray !== undefined)
        minimizeToTray = settings.minimize_to_tray !== 'false';
      pagespeedKeySet = settings.pagespeed_api_key_set === 'true';
      pagespeedRemoveKey = false;
      if (settings.ai_enabled) aiEnabled = settings.ai_enabled === 'true';
      aiKeySet = settings.ai_api_key_set === 'true';
      aiRemoveKey = false;
      if (settings.ai_base_url) aiBaseUrl = settings.ai_base_url;
      if (settings.ai_model) aiModel = settings.ai_model;
      if (settings.agency_name) agencyName = settings.agency_name;
      if (settings.agency_color) agencyColor = settings.agency_color;
      if (settings.agency_logo) agencyLogo = settings.agency_logo;
      agencyLogoRemove = false;
      telegramTokenSet = settings.telegram_bot_token_set === 'true';
      telegramRemoveToken = false;
      telegramChatIdSet = settings.telegram_chat_id_set === 'true';
      telegramRemoveChatId = false;
      testAlertMessage = null;
    } catch (e) {
      console.warn('Failed to load settings:', e);
    }
  }

  async function save() {
    saving = true;
    try {
      const settings: SettingsMap = {
        language,
        theme,
        density,
        page_size: pageSize,
        max_depth: maxDepth,
        respect_robots: respectRobots.toString(),
        check_sitemap: checkSitemap.toString(),
        check_semantics: checkSemantics.toString(),
        max_crawl_time: maxCrawlTime,
        notifications_enabled: notificationsEnabled.toString(),
        minimize_to_tray: minimizeToTray.toString(),
        ai_enabled: aiEnabled.toString(),
        ai_base_url: aiBaseUrl,
        ai_model: aiModel,
        agency_name: agencyName,
        agency_color: agencyColor,
      };
      if (agencyLogo) settings.agency_logo = agencyLogo;
      else if (agencyLogoRemove) settings.agency_logo = '';
      if (pagespeedApiKey) settings.pagespeed_api_key = pagespeedApiKey;
      else if (pagespeedRemoveKey) settings.pagespeed_api_key = '';
      if (aiApiKey) settings.ai_api_key = aiApiKey;
      else if (aiRemoveKey) settings.ai_api_key = '';
      if (telegramBotToken) settings.telegram_bot_token = telegramBotToken;
      else if (telegramRemoveToken) settings.telegram_bot_token = '';
      if (telegramChatId) settings.telegram_chat_id = telegramChatId;
      else if (telegramRemoveChatId) settings.telegram_chat_id = '';
      await saveSettings(settings);
      setLocale(language as Locale);
      applyAppTheme(theme);
      applyAppDensity(density);
      onsave?.(settings);
      open = false;
    } catch (e) {
      console.error('Failed to save settings:', e);
    } finally {
      saving = false;
    }
  }

  const languageLabel = $derived(language === 'en' ? m['language.en']() : m['language.es']());

  async function sendTestAlert() {
    testingAlert = true;
    testAlertMessage = null;
    try {
      const result = await testAlertNotification(null);
      if (result.desktop_sent && result.telegram_sent) {
        testAlertMessage = m['settings.alerts_test_telegram_sent']();
        toast.success(testAlertMessage);
      } else if (result.desktop_sent) {
        testAlertMessage = result.telegram_configured
          ? m['settings.alerts_test_sent']()
          : m['settings.alerts_test_telegram_missing']();
        toast.success(testAlertMessage);
      } else {
        testAlertMessage = m['settings.alerts_test_failed']();
        toast.error(testAlertMessage);
      }
    } catch (e) {
      testAlertMessage = m['settings.alerts_test_failed']();
      toast.error(String(e));
    } finally {
      testingAlert = false;
    }
  }

  async function checkUpdates() {
    updaterStatus = 'checking';
    updaterError = null;
    updaterVersion = null;
    updaterProgress = 0;
    const result = await checkForUpdates();
    if (result.error) {
      updaterError = result.error;
      updaterStatus = 'idle';
      return;
    }
    if (result.version) {
      updaterVersion = result.version;
      updaterStatus = 'available';
    } else {
      updaterStatus = 'idle';
      updaterError = null;
      updaterVersion = null;
    }
  }

  async function installUpdate() {
    updaterStatus = 'installing';
    updaterError = null;
    updaterProgress = 0;
    try {
      await downloadAndInstall((percent) => (updaterProgress = percent));
    } catch (e) {
      updaterError = e instanceof Error ? e.message : String(e);
      updaterStatus = updaterVersion ? 'available' : 'idle';
      return;
    }
    updaterStatus = 'restart';
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content
    class="settings-dialog max-h-[90dvh] overflow-y-auto sm:max-h-[min(90dvh,640px)] sm:max-w-lg"
  >
    <Dialog.Header>
      <Dialog.Title>{m['settings.title']()}</Dialog.Title>
    </Dialog.Header>

    <div class="flex flex-col gap-4">
      <div class="grid gap-1.5">
        <Label for="lang">{m['language.label']()}</Label>
        <Select.Root type="single" bind:value={language}>
          <Select.Trigger id="lang" class="w-full">
            <span data-slot="select-value">{languageLabel}</span>
          </Select.Trigger>
          <Select.Content>
            <Select.Item value="en" label={m['language.en']()} />
            <Select.Item value="es" label={m['language.es']()} />
          </Select.Content>
        </Select.Root>
      </div>

      <div class="grid gap-1.5">
        <Label for="theme">{m['theme.label']()}</Label>
        <Select.Root type="single" bind:value={theme}>
          <Select.Trigger id="theme" class="w-full">
            <span data-slot="select-value">
              {theme === 'light'
                ? m['theme.light']()
                : theme === 'dark'
                  ? m['theme.dark']()
                  : m['theme.system']()}
            </span>
          </Select.Trigger>
          <Select.Content>
            <Select.Item value="system" label={m['theme.system']()} />
            <Select.Item value="light" label={m['theme.light']()} />
            <Select.Item value="dark" label={m['theme.dark']()} />
          </Select.Content>
        </Select.Root>
      </div>

      <div class="grid gap-1.5">
        <Label for="density">{m['settings.density']()}</Label>
        <Select.Root type="single" bind:value={density}>
          <Select.Trigger id="density" class="w-full">
            <span data-slot="select-value">
              {density === 'compact' ? m['density.compact']() : m['density.comfortable']()}
            </span>
          </Select.Trigger>
          <Select.Content>
            <Select.Item value="comfortable" label={m['density.comfortable']()} />
            <Select.Item value="compact" label={m['density.compact']()} />
          </Select.Content>
        </Select.Root>
      </div>

      <div class="grid gap-1.5">
        <Label for="page-size">{m['settings.page_size']()}</Label>
        <Select.Root type="single" bind:value={pageSize}>
          <Select.Trigger id="page-size" class="w-full">
            <span data-slot="select-value">{pageSize}</span>
          </Select.Trigger>
          <Select.Content>
            <Select.Item value="25" label="25" />
            <Select.Item value="50" label="50" />
            <Select.Item value="100" label="100" />
            <Select.Item value="200" label="200" />
          </Select.Content>
        </Select.Root>
      </div>

      <Separator />

      <div class="grid gap-2 pt-1">
        <div class="flex items-center gap-2">
          <Checkbox bind:checked={notificationsEnabled} id="cfg-notifications" />
          <Label for="cfg-notifications" class="cursor-pointer font-normal">
            {m['settings.notifications']()}
          </Label>
        </div>
        {#if !mobileDevice}
          <div class="flex items-center gap-2">
            <Checkbox bind:checked={minimizeToTray} id="cfg-minimize-to-tray" />
            <Label for="cfg-minimize-to-tray" class="cursor-pointer font-normal">
              {m['settings.minimize_to_tray']()}
            </Label>
          </div>
          <p class="text-xs text-muted-foreground">{m['settings.minimize_to_tray_hint']()}</p>
        {/if}
      </div>

      <Separator />

      <div class="grid gap-1.5">
        <Label for="pagespeed-key">{m['settings.pagespeed_api_key']()}</Label>
        <Input
          id="pagespeed-key"
          type="password"
          bind:value={pagespeedApiKey}
          autocomplete="off"
          placeholder={pagespeedKeySet
            ? m['settings.pagespeed_api_key_saved']()
            : m['settings.pagespeed_api_key_placeholder']()}
        />
        <p class="text-xs text-muted-foreground">{m['settings.pagespeed_api_key_hint']()}</p>
        {#if pagespeedKeySet && !pagespeedRemoveKey}
          <Button
            variant="ghost"
            class="h-6 w-fit px-2 text-xs text-destructive"
            onclick={() => {
              pagespeedRemoveKey = true;
              pagespeedApiKey = '';
            }}
          >
            {m['settings.pagespeed_api_key_clear']()}
          </Button>
        {/if}
      </div>

      <Separator />

      <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
        {m['settings.ai_assistant']()}
      </h3>
      <div class="grid gap-2 pt-1">
        <div class="flex items-center gap-2">
          <Checkbox bind:checked={aiEnabled} id="cfg-ai-enabled" />
          <Label for="cfg-ai-enabled" class="cursor-pointer font-normal">
            {m['settings.ai_enabled']()}
          </Label>
        </div>
        <p class="text-xs text-muted-foreground">{m['settings.ai_enabled_hint']()}</p>
      </div>
      <div class="grid gap-1.5">
        <Label for="ai-api-key">{m['settings.ai_api_key']()}</Label>
        <Input
          id="ai-api-key"
          type="password"
          bind:value={aiApiKey}
          autocomplete="off"
          placeholder={aiKeySet
            ? m['settings.ai_api_key_saved']()
            : m['settings.ai_api_key_placeholder']()}
        />
        <p class="text-xs text-muted-foreground">{m['settings.ai_api_key_hint']()}</p>
        {#if aiKeySet && !aiRemoveKey}
          <Button
            variant="ghost"
            class="h-6 w-fit px-2 text-xs text-destructive"
            onclick={() => {
              aiRemoveKey = true;
              aiApiKey = '';
            }}
          >
            {m['settings.ai_api_key_clear']()}
          </Button>
        {/if}
      </div>
      <div class="grid gap-1.5">
        <Label for="ai-base-url">{m['settings.ai_base_url']()}</Label>
        <Input
          id="ai-base-url"
          type="text"
          bind:value={aiBaseUrl}
          placeholder={m['settings.ai_base_url_placeholder']()}
        />
      </div>
      <div class="grid gap-1.5">
        <Label for="ai-model">{m['settings.ai_model']()}</Label>
        <Input
          id="ai-model"
          type="text"
          bind:value={aiModel}
          placeholder={m['settings.ai_model_placeholder']()}
        />
      </div>

      <Separator />

      <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
        {m['settings.telegram']()}
      </h3>
      <div class="grid gap-1.5">
        <Label for="telegram-bot-token">{m['settings.telegram_bot_token']()}</Label>
        <Input
          id="telegram-bot-token"
          type="password"
          bind:value={telegramBotToken}
          autocomplete="off"
          placeholder={telegramTokenSet
            ? m['settings.telegram_bot_token_saved']()
            : m['settings.telegram_bot_token_placeholder']()}
        />
        <p class="text-xs text-muted-foreground">{m['settings.telegram_bot_token_hint']()}</p>
        {#if telegramTokenSet && !telegramRemoveToken}
          <Button
            variant="ghost"
            class="h-6 w-fit px-2 text-xs text-destructive"
            onclick={() => {
              telegramRemoveToken = true;
              telegramBotToken = '';
            }}
          >
            {m['settings.telegram_bot_token_clear']()}
          </Button>
        {/if}
      </div>
      <div class="grid gap-1.5">
        <Label for="telegram-chat-id">{m['settings.telegram_chat_id']()}</Label>
        <Input
          id="telegram-chat-id"
          type="password"
          bind:value={telegramChatId}
          autocomplete="off"
          placeholder={telegramChatIdSet
            ? m['settings.telegram_chat_id_saved']()
            : m['settings.telegram_chat_id_placeholder']()}
        />
        <p class="text-xs text-muted-foreground">{m['settings.telegram_chat_id_hint']()}</p>
        {#if telegramChatIdSet && !telegramRemoveChatId}
          <Button
            variant="ghost"
            class="h-6 w-fit px-2 text-xs text-destructive"
            onclick={() => {
              telegramRemoveChatId = true;
              telegramChatId = '';
            }}
          >
            {m['settings.telegram_chat_id_clear']()}
          </Button>
        {/if}
      </div>
      <div class="flex flex-col gap-2">
        <div class="flex items-center gap-2">
          <Button variant="outline" onclick={sendTestAlert} disabled={testingAlert}>
            {testingAlert ? m['settings.alerts_test_sending']() : m['settings.alerts_test']()}
          </Button>
          {#if testAlertMessage}
            <span class="text-sm text-muted-foreground">{testAlertMessage}</span>
          {/if}
        </div>
      </div>

      <Separator />

      <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
        {m['settings.default_config']()}
      </h3>
      <div class="grid gap-1.5">
        <Label for="max-depth">{m['config.max_depth']()}</Label>
        <Input id="max-depth" type="number" bind:value={maxDepth} min="1" max="50" />
      </div>

      <div class="grid gap-1.5">
        <Label for="crawl-time">{m['config.time_limit']()}</Label>
        <Input id="crawl-time" type="number" bind:value={maxCrawlTime} min="60" max="86400" />
      </div>

      <div class="grid gap-2 pt-1">
        <div class="flex items-center gap-2">
          <Checkbox bind:checked={respectRobots} id="cfg-respect-robots" />
          <Label for="cfg-respect-robots" class="cursor-pointer font-normal">
            {m['config.respect_robots']()}
          </Label>
        </div>
        <div class="flex items-center gap-2">
          <Checkbox bind:checked={checkSitemap} id="cfg-check-sitemap" />
          <Label for="cfg-check-sitemap" class="cursor-pointer font-normal">
            {m['config.check_sitemap']()}
          </Label>
        </div>
        <div class="flex items-center gap-2">
          <Checkbox bind:checked={checkSemantics} id="cfg-check-semantics" />
          <Label for="cfg-check-semantics" class="cursor-pointer font-normal">
            {m['config.check_semantics']()}
          </Label>
        </div>
      </div>
    </div>

    <Separator />

    <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
      {m['settings.update']()}
    </h3>
    <div class="flex flex-col gap-2">
      {#if updaterStatus === 'available'}
        <p class="text-sm text-muted-foreground">
          {m['updater.available']({ version: updaterVersion ?? '' })}
        </p>
        <Button onclick={installUpdate}>{m['updater.download']()}</Button>
      {:else if updaterStatus === 'installing'}
        <div class="flex items-center gap-2">
          <span
            class="h-4 w-4 animate-spin rounded-full border-2 border-primary border-t-transparent"
          ></span>
          <span class="text-sm text-muted-foreground">
            {m['updater.installing']()}
            {updaterProgress}%
          </span>
        </div>
      {:else if updaterStatus === 'restart'}
        <p class="text-sm text-muted-foreground">{m['updater.install']()}</p>
        <Button onclick={relaunchApp}>{m['updater.install']()}</Button>
      {:else if updaterStatus === 'checking'}
        <div class="flex items-center gap-2">
          <span
            class="h-4 w-4 animate-spin rounded-full border-2 border-primary border-t-transparent"
          ></span>
          <span class="text-sm text-muted-foreground">{m['updater.checking']()}</span>
        </div>
      {:else}
        <div class="flex items-center gap-2">
          <Button variant="outline" onclick={checkUpdates}>{m['updater.check']()}</Button>
          {#if updaterError}
            <span class="text-sm text-destructive">
              {m['updater.error']({ error: updaterError })}
            </span>
          {/if}
        </div>
      {/if}
    </div>

    <Separator />

    <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
      {m['settings.sponsors_title']()}
    </h3>
    <div class="flex flex-col gap-2">
      <p class="text-sm text-muted-foreground">{m['settings.sponsors_text']()}</p>
      <div class="flex flex-wrap items-center gap-2">
        <a
          href="https://github.com/sponsors/irving-frias"
          target="_blank"
          rel="noreferrer"
          class={buttonVariants({ variant: 'outline' })}
        >
          {m['settings.sponsors_github']()}
        </a>
        <a
          href="https://paypal.me/IrvingFriasMX"
          target="_blank"
          rel="noreferrer"
          class={buttonVariants({ variant: 'outline' })}
        >
          {m['settings.sponsors_paypal']()}
        </a>
      </div>
    </div>

    <Separator />

    <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
      {m['settings.brand_title']()}
    </h3>
    <div class="flex flex-col gap-2">
      <p class="text-sm text-muted-foreground">{m['settings.brand_text']()}</p>
      <div class="grid gap-2">
        <Label for="agency-name">{m['settings.brand_name']()}</Label>
        <Input id="agency-name" bind:value={agencyName} />
      </div>
      <div class="grid gap-2">
        <Label for="agency-logo">{m['settings.brand_logo']()}</Label>
        <input
          id="agency-logo"
          type="file"
          accept="image/png,image/jpeg"
          onchange={onAgencyLogoFile}
        />
        {#if agencyLogo}
          <div class="flex items-center gap-2">
            <img src={agencyLogo} alt="" class="h-10 max-w-40 object-contain" />
            <Button
              variant="outline"
              onclick={() => {
                agencyLogo = '';
                agencyLogoRemove = true;
              }}
            >
              {m['settings.brand_logo_remove']()}
            </Button>
          </div>
        {/if}
      </div>
      <div class="grid gap-2">
        <Label for="agency-color">{m['settings.brand_color']()}</Label>
        <input id="agency-color" type="color" bind:value={agencyColor} />
      </div>
    </div>

    <Separator />

    <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
      {m['settings.maintenance_title']()}
    </h3>
    <div class="flex flex-col gap-2">
      <p class="text-sm text-muted-foreground">{m['settings.maintenance_text']()}</p>
      <div class="flex flex-wrap items-center gap-2">
        <Button variant="outline" onclick={runCleanupOrphans} disabled={cleaningOrphans}>
          {cleaningOrphans
            ? m['settings.maintenance_cleaning']()
            : m['settings.maintenance_clean']()}
        </Button>
        {#if cleanupResult}
          <span class="text-sm text-muted-foreground">{cleanupResult}</span>
        {/if}
      </div>
    </div>

    <Separator />

    <h3 class="text-sm font-semibold uppercase tracking-wider text-muted-foreground">
      {m['settings.storage_title']()}
    </h3>
    <div class="flex flex-col gap-2">
      <p class="text-sm text-muted-foreground">{m['settings.storage_hint']()}</p>
      {#if storage}
        <div class="storage-rows">
          <div class="storage-row">
            <span>{m['settings.storage_database']()}</span>
            <span>{formatBytes(storage.db_bytes)}</span>
          </div>
          <div class="storage-row">
            <span>{m['settings.storage_wal']()}</span>
            <span>{formatBytes(storage.wal_bytes)}</span>
          </div>
          <div class="storage-row">
            <span>{m['settings.storage_html_spool']()}</span>
            <span>{formatBytes(storage.html_spool_bytes)}</span>
          </div>
          <div class="storage-row">
            <span>
              {m['settings.storage_screenshots']({
                count: storage.screenshots_count.toLocaleString(),
              })}
            </span>
            <span>{formatBytes(storage.screenshots_bytes)}</span>
          </div>
          <div class="storage-row">
            <span>{m['settings.storage_pages']()}</span>
            <span>{storage.pages.toLocaleString()}</span>
          </div>
          <div class="storage-row">
            <span>{m['settings.storage_snapshots']()}</span>
            <span>{storage.snapshots.toLocaleString()}</span>
          </div>
          <div class="storage-row">
            <span>{m['settings.storage_cached']()}</span>
            <span>
              {m['settings.storage_cached_value']({
                pagespeed: storage.pagespeed_cached.toLocaleString(),
                crux: storage.crux_cached.toLocaleString(),
              })}
            </span>
          </div>
        </div>
      {:else}
        <p class="text-sm text-muted-foreground">{m['settings.storage_loading']()}</p>
      {/if}
      <div class="flex flex-wrap items-center gap-2">
        <Button
          variant="outline"
          size="sm"
          onclick={loadStorageUsage}
          disabled={loadingStorage || storageAction !== null}
        >
          {m['settings.storage_refresh']()}
        </Button>
        <Button
          variant="outline"
          size="sm"
          onclick={removeScreenshots}
          disabled={storageAction !== null || !storage || storage.screenshots_count === 0}
        >
          {storageAction === 'screenshots'
            ? m['settings.storage_busy']()
            : m['settings.storage_clear_screenshots']()}
        </Button>
        <Button
          variant="outline"
          size="sm"
          onclick={runClearCaches}
          disabled={storageAction !== null}
        >
          {storageAction === 'caches'
            ? m['settings.storage_busy']()
            : m['settings.storage_clear_caches']()}
        </Button>
        <Button
          variant="outline"
          size="sm"
          onclick={compactDatabase}
          disabled={storageAction !== null}
        >
          {storageAction === 'vacuum'
            ? m['settings.storage_busy']()
            : m['settings.storage_vacuum']()}
        </Button>
      </div>
    </div>

    <Dialog.Footer>
      <Button variant="outline" onclick={() => (open = false)}>{m['settings.cancel']()}</Button>
      <Button onclick={save} disabled={saving}>
        {saving ? m['settings.saving']() : m['settings.save']()}
      </Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>

<style>
  .storage-rows {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-hover);
    font-size: 0.85rem;
  }

  .storage-row {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .storage-row span:last-child {
    color: var(--text);
    text-align: right;
  }

  @media (max-width: 767px) {
    :global(.settings-dialog input:not([type='checkbox']):not([type='radio']):not([type='color'])) {
      min-height: 44px;
      font-size: 16px;
    }

    :global(.settings-dialog button),
    :global(.settings-dialog a),
    :global(.settings-dialog [data-slot='select-trigger']),
    :global(.settings-dialog label) {
      min-height: 44px;
    }

    :global(.settings-dialog p),
    :global(.settings-dialog span) {
      overflow-wrap: anywhere;
    }

    :global(.settings-dialog [data-slot='dialog-footer']) {
      flex-direction: column-reverse;
    }

    :global(.settings-dialog [data-slot='dialog-footer'] button) {
      width: 100%;
    }
  }
</style>
