<script lang="ts">
  import {
    Palette,
    Sliders,
    Download,
    Cpu,
    Info,
    Moon,
    Zap,
    Sun,
    FolderOpen,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import EnginePanel from './EnginePanel.svelte';
  import AboutCreator from './AboutCreator.svelte';
  import type {
    AppSettings,
    ComponentStatus,
    DevicePreference,
    DownloadProgressEvent,
    EngineRuntimeSnapshot,
    GpuInfo,
    InferenceQuality,
    ModelId,
    Theme,
  } from '../types';

  export type SettingsTab = 'appearance' | 'processing' | 'export' | 'engine' | 'about';

  let {
    tab = $bindable<SettingsTab>('appearance'),
    settings,
    engine,
    components,
    gpus,
    portableRoot,
    downloadProgress,
    downloading,
    loadingEngine,
    isDesktop,
    onupdate,
    onpickfolder,
    oninstall,
    onimport,
    onpause,
    onload,
    onunload,
    onselectmodel,
  }: {
    tab: SettingsTab;
    settings: AppSettings;
    engine: EngineRuntimeSnapshot;
    components: ComponentStatus[];
    gpus: GpuInfo[];
    portableRoot: string;
    downloadProgress: DownloadProgressEvent | null;
    downloading: boolean;
    loadingEngine: boolean;
    isDesktop: boolean;
    onupdate: (next: AppSettings) => void;
    onpickfolder: () => void;
    oninstall: (id?: string) => void;
    onimport: (id: string, filename: string) => void;
    onpause: () => void;
    onload: (modelId?: ModelId) => void;
    onunload: () => void;
    onselectmodel?: (modelId: ModelId) => void;
  } = $props();

  const tabs: { id: SettingsTab; label: string }[] = [
    { id: 'appearance', label: 'Look' },
    { id: 'processing', label: 'AI' },
    { id: 'export', label: 'Export' },
    { id: 'engine', label: 'Engine' },
    { id: 'about', label: 'About' },
  ];

  function patch(partial: Partial<AppSettings>) {
    onupdate({ ...settings, ...partial });
  }
</script>

<div class="settings-tabs" role="tablist" aria-label="Settings categories">
  {#each tabs as item}
    <button
      role="tab"
      aria-selected={tab === item.id}
      class:active={tab === item.id}
      onclick={() => (tab = item.id)}
    >
      {#if item.id === 'appearance'}
        <Palette size={15} />
      {:else if item.id === 'processing'}
        <Sliders size={15} />
      {:else if item.id === 'export'}
        <Download size={15} />
      {:else if item.id === 'engine'}
        <Cpu size={15} />
      {:else}
        <Info size={15} />
      {/if}
      <span>{item.label}</span>
    </button>
  {/each}
</div>

<div style="padding-top: 14px;">
  {#if tab === 'appearance'}
    <section class="settings-section">
      <h3>Your workspace, your style</h3>
      <fieldset class="theme-choices">
        <legend>Theme</legend>
        {#each ['dark', 'neon', 'light'] as option}
          <label
            class="theme-choice"
            class:chosen={settings.theme === option}
            use:tooltip={option === 'dark'
              ? 'Deep indigo charcoal with violet accents.'
              : option === 'neon'
                ? 'Cyberpunk futuristic yellow, magenta & cobalt glow.'
                : 'Bright crisp surfaces with royal violet accents.'}
          >
            <input
              type="radio"
              name="theme"
              value={option}
              checked={settings.theme === option}
              onchange={() => patch({ theme: option as Theme })}
            />
            {#if option === 'dark'}
              <Moon size={19} />
            {:else if option === 'neon'}
              <Zap size={19} />
            {:else}
              <Sun size={19} />
            {/if}
            <span>{option === 'dark' ? 'Dark' : option === 'neon' ? 'Neon' : 'Light'}</span>
          </label>
        {/each}
      </fieldset>
      <p>Changes apply immediately and are saved inside your portable folder.</p>

      <div class="control-row">
        <label class="control-label" for="motion-pref">Motion preference</label>
        <select
          id="motion-pref"
          value={settings.motion}
          onchange={(e) => patch({ motion: e.currentTarget.value as 'auto' | 'reduced' })}
          use:tooltip={'Windows reduced-motion always takes precedence. Neon glow also pauses while minimized.'}
        >
          <option value="auto">Follow Windows preference</option>
          <option value="reduced">Reduced motion</option>
        </select>
      </div>

      <label class="check-row" use:tooltip={'Show the animated brand curtain on app launch.'}>
        <input
          type="checkbox"
          checked={settings.showCurtain}
          onchange={(e) => patch({ showCurtain: e.currentTarget.checked })}
        />
        <span>
          Show startup curtain on launch
          <small>Press Escape anytime to skip straight into the studio.</small>
        </span>
      </label>

      <label class="check-row" use:tooltip={'Automatically hide status & save confirmation banners after a delay. Hover pauses the timer; errors always stay visible.'}>
        <input
          type="checkbox"
          checked={settings.autoCloseNotices}
          onchange={(e) => patch({ autoCloseNotices: e.currentTarget.checked })}
        />
        <span>
          Auto-close info messages
          <small>Hovering a toast pauses the timer so you can click Reveal easily.</small>
        </span>
      </label>

      {#if settings.autoCloseNotices}
        <div class="control-row">
          <label class="control-label" for="notice-secs">Auto-close delay</label>
          <select
            id="notice-secs"
            value={String(settings.noticeDurationSecs)}
            onchange={(e) => patch({ noticeDurationSecs: Number(e.currentTarget.value) })}
          >
            <option value="5">5 seconds</option>
            <option value="10">10 seconds (Default)</option>
            <option value="15">15 seconds</option>
          </select>
        </div>
      {/if}
    </section>

    <section class="settings-section">
      <h3>Viewport preview quality</h3>
      <div class="control-row">
        <label class="control-label" for="preview-quality">Preview resolution</label>
        <select
          id="preview-quality"
          value={settings.previewQuality}
          onchange={(e) =>
            patch({
              previewQuality: e.currentTarget.value as 'native' | 'balanced' | 'fast',
            })}
          use:tooltip={'Controls canvas preview sharpness vs RAM. Saved exports ALWAYS use 100% native lossless pixels.'}
        >
          <option value="native">Native 1:1 (Crispest · Full original pixels)</option>
          <option value="balanced">Balanced (Max 2048 px · Faster on 4K+ art)</option>
          <option value="fast">Fast / Low Memory (Max 1024 px)</option>
        </select>
      </div>
      <p>
        Applies immediately to the live viewport. Exported PNG, WebP, JPG, and PSD files always preserve full native resolution.
      </p>
    </section>
  {:else if tab === 'processing'}
    <section class="settings-section">
      <h3>Active AI model &amp; tiling quality</h3>
      <div class="control-row">
        <label class="control-label" for="active-model-pref">Default AI cutout model</label>
        <select
          id="active-model-pref"
          value={settings.activeModel}
          onchange={(e) => patch({ activeModel: e.currentTarget.value as ModelId })}
          use:tooltip={'Hybrid Fuse combines BEN3 pocket removal with ToonOut anime lineart precision (recommended). Or pick standalone BEN3 FP32 / ToonOut.'}
        >
          <option value="hybrid">Hybrid Fuse (BEN3 + ToonOut · Recommended)</option>
          <option value="ben3-fp32">BEN3 Selected-Head (FP32 · 412 MiB)</option>
          <option value="toonout">ToonOut (BiRefNet F16 · Classic Anime, 420 MiB)</option>
        </select>
      </div>

      <div class="control-row">
        <label class="control-label" for="quality-pref">Inference resolution mode</label>
        <select
          id="quality-pref"
          value={settings.refinement.inferenceQuality}
          onchange={(e) =>
            patch({
              refinement: {
                ...settings.refinement,
                inferenceQuality: e.currentTarget.value as InferenceQuality,
              },
            })}
          use:tooltip={'HD Auto-Tile combines global context with 1:1 overlapping tiles on tall/high-res renders to stop 1024px detail loss.'}
        >
          <option value="hd-auto-tile">HD Auto-Tile (Recommended · Global + Overlapping Tiles)</option>
          <option value="standard">Standard Single-Pass (1024 px · Fastest)</option>
          <option value="ultra-tile">Ultra Tile (Dense Multi-Tile + Fine Pass)</option>
        </select>
      </div>

      <label
        class="check-row"
        use:tooltip={'Averages a normal pass with a horizontally mirrored pass to smooth asymmetric hair silhouettes and ribbons (2x inference time).'}
      >
        <input
          type="checkbox"
          checked={settings.refinement.flipEnsemble}
          onchange={(e) =>
            patch({
              refinement: { ...settings.refinement, flipEnsemble: e.currentTarget.checked },
            })}
        />
        <span>
          2x Flip Ensemble (Horizontal TTA)
          <small>Boosts tricky hair tips &amp; asymmetric clothing boundaries.</small>
        </span>
      </label>
    </section>

    <section class="settings-section">
      <h3>Compute device &amp; VRAM hygiene</h3>
      <div class="control-row">
        <label class="control-label" for="device-pref">Compute backend</label>
        <select
          id="device-pref"
          value={settings.device}
          onchange={(e) => patch({ device: e.currentTarget.value as DevicePreference })}
          use:tooltip={'Auto selects DirectML (for BEN3) or Vulkan (for ToonOut) GPU and falls back to CPU seamlessly if VRAM runs short.'}
        >
          <option value="auto">Auto · Best DirectML / Vulkan GPU (Recommended)</option>
          <option value="gpu">Force GPU (DirectML / Vulkan)</option>
          <option value="cpu">Force CPU (Low VRAM / Compatibility)</option>
        </select>
      </div>

      <div class="control-row">
        <label class="control-label" for="idle-unload">Auto-unload VRAM when idle</label>
        <select
          id="idle-unload"
          value={String(settings.idleUnloadSecs)}
          onchange={(e) => patch({ idleUnloadSecs: Number(e.currentTarget.value) })}
          use:tooltip={'Reclaims 100% of GPU VRAM automatically after inactivity (0 MB idle).'}
        >
          <option value="30">After 30 seconds</option>
          <option value="60">After 60 seconds (Recommended)</option>
          <option value="300">After 5 minutes</option>
          <option value="0">Keep loaded until exit</option>
        </select>
      </div>
      <p>
        Automatic idle unload keeps AlphaForge's memory footprint at zero while you paint or work in ComfyUI.
      </p>
    </section>

    <section class="settings-section">
      <h3>Standard-mode aspect handling</h3>
      <div class="control-row">
        <label class="control-label" for="aspect-pref">Non-square framing (Standard 1024px mode)</label>
        <select
          id="aspect-pref"
          value={settings.refinement.aspectMode}
          onchange={(e) =>
            patch({
              refinement: {
                ...settings.refinement,
                aspectMode: e.currentTarget.value as 'stretch' | 'letterbox',
              },
            })}
          use:tooltip={'Applies in Standard Single-Pass mode. HD Auto-Tile and Ultra Tile always crop 1:1 undistorted square tiles.'}
        >
          <option value="stretch">Stretch to 1024x1024 (Fast single pass)</option>
          <option value="letterbox">Preserve aspect ratio (Edge-padded letterbox)</option>
        </select>
      </div>
    </section>
  {:else if tab === 'export'}
    <section class="settings-section">
      <h3>Default destination &amp; naming</h3>
      <div class="control-row">
        <label class="control-label" for="out-dir">Output folder (leave blank to save beside source)</label>
        <div style="display: flex; gap: 6px;">
          <input
            id="out-dir"
            type="text"
            value={settings.export.outputDir}
            placeholder="Same folder as source image"
            onchange={(e) =>
              patch({ export: { ...settings.export, outputDir: e.currentTarget.value } })}
          />
          <button
            class="secondary"
            style="min-height: 33px; padding: 0 10px;"
            onclick={onpickfolder}
            use:tooltip={'Choose a default output directory for Single & Batch exports.'}
          >
            <FolderOpen size={14} />
          </button>
        </div>
      </div>

      <div class="control-row">
        <label class="control-label" for="tpl-bg">Cutout naming template</label>
        <input
          id="tpl-bg"
          type="text"
          value={settings.export.namingTemplate}
          onchange={(e) =>
            patch({ export: { ...settings.export, namingTemplate: e.currentTarget.value } })}
          use:tooltip={'Use {name} for original filename stem, e.g. {name}_alpha or {name}_nobg.'}
        />
      </div>

      <div class="control-row">
        <label class="control-label" for="tpl-meta">Metadata-only naming template</label>
        <input
          id="tpl-meta"
          type="text"
          value={settings.export.metadataOnlyTemplate}
          onchange={(e) =>
            patch({
              export: { ...settings.export, metadataOnlyTemplate: e.currentTarget.value },
            })}
          use:tooltip={'Filename template when running Metadata Only byte-lossless strip.'}
        />
      </div>

      <label class="check-row">
        <input
          type="checkbox"
          checked={settings.export.mirrorSubfolders}
          onchange={(e) =>
            patch({ export: { ...settings.export, mirrorSubfolders: e.currentTarget.checked } })}
        />
        <span>
          Mirror subfolder structure in batch exports
          <small>Preserves nested folder hierarchy when importing whole directories.</small>
        </span>
      </label>

      <label class="check-row">
        <input
          type="checkbox"
          checked={settings.export.allowOverwrite}
          onchange={(e) =>
            patch({ export: { ...settings.export, allowOverwrite: e.currentTarget.checked } })}
        />
        <span>
          Allow overwriting existing output files
          <small>Off by default: appends _2, _3 automatically and never overwrites source files.</small>
        </span>
      </label>

      <div class="fit-guide">
        <strong>Portable folder location</strong>
        <p style="word-break: break-all;">{portableRoot}</p>
      </div>
    </section>
  {:else if tab === 'engine'}
    <EnginePanel
      {engine}
      {components}
      {gpus}
      {downloadProgress}
      {downloading}
      {loadingEngine}
      {isDesktop}
      {oninstall}
      {onimport}
      {onpause}
      {onload}
      {onunload}
      onselectmodel={onselectmodel ?? ((m) => patch({ activeModel: m }))}
    />
  {:else}
    <AboutCreator />
  {/if}
</div>
