<script lang="ts">
  import {
    ImagePlus,
    FolderOpen,
    ClipboardPaste,
    FilePlus2,
    Scissors,
    ShieldOff,
    Sparkles,
    History,
    CircleHelp,
    Settings2,
    Moon,
    Zap,
    Sun,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import EngineLight, { type EngineLightState } from './EngineLight.svelte';
  import type { OperationMode, Theme } from '../types';

  let {
    mode,
    theme,
    engineState,
    engineLabel,
    engineHint,
    historyCount,
    hasItems,
    busy,
    activeDrawer,
    onopenfiles,
    onopenfolder,
    onpaste,
    onnew,
    onmode,
    ontheme,
    ondrawer,
    onengine,
  }: {
    mode: OperationMode;
    theme: Theme;
    engineState: EngineLightState;
    engineLabel: string;
    engineHint: string;
    historyCount: number;
    hasItems: boolean;
    busy: boolean;
    activeDrawer: 'settings' | 'help' | 'history' | null;
    onopenfiles: () => void;
    onopenfolder: () => void;
    onpaste: () => void;
    onnew: () => void;
    onmode: (m: OperationMode) => void;
    ontheme: () => void;
    ondrawer: (d: 'settings' | 'help' | 'history') => void;
    onengine: () => void;
  } = $props();
</script>

<header class="topbar">
  <div class="brand" use:tooltip={'AlphaForge · Lossless local AI anime background removal & metadata stripping'}>
    <img src="/logo.png" alt="AlphaForge" />
    <span>Alpha<b>Forge</b><small>LOCAL AI MATTING</small></span>
  </div>

  <div class="file-actions">
    <button
      class="header-button"
      disabled={busy}
      onclick={onopenfiles}
      use:tooltip={'Open PNG, JPG, WebP, BMP, or TIFF images · Ctrl+O'}
    >
      <ImagePlus size={15} /> Open
    </button>
    <button
      class="header-button subtle"
      disabled={busy}
      onclick={onopenfolder}
      use:tooltip={'Import an entire folder (scans subfolders for PNG, JPG, WebP, BMP, TIFF) · Ctrl+Shift+O'}
    >
      <FolderOpen size={15} /> Folder
    </button>
    <button
      class="header-button subtle"
      disabled={busy}
      onclick={onpaste}
      use:tooltip={'Paste an image directly from the Windows clipboard · Ctrl+V'}
    >
      <ClipboardPaste size={15} /> Paste
    </button>
    <button
      class="header-button subtle"
      disabled={busy || !hasItems}
      onclick={onnew}
      use:tooltip={hasItems
        ? 'Clear active image, queue & brush edits and start fresh (your saved files stay intact) · Ctrl+N'
        : 'Workspace is already clean.'}
    >
      <FilePlus2 size={15} /> New
    </button>
  </div>

  <div class="mode-switch" role="radiogroup" aria-label="Operation mode">
    <button
      role="radio"
      aria-checked={mode === 'removeBg'}
      class:active={mode === 'removeBg'}
      onclick={() => onmode('removeBg')}
      use:tooltip={'Remove background with the active AI engine (BEN3 / ToonOut) and keep original prompt/workflow metadata (unless Strip Metadata is checked in Output).'}
    >
      <Scissors size={14} /> Remove BG
    </button>
    <button
      role="radio"
      aria-checked={mode === 'bgAndStripMeta'}
      class:active={mode === 'bgAndStripMeta'}
      onclick={() => onmode('bgAndStripMeta')}
      use:tooltip={'Remove background with AI AND strip all ComfyUI/A1111 prompt, workflow, and EXIF metadata chunks.'}
    >
      <Sparkles size={14} /> BG + Strip Meta
    </button>
    <button
      role="radio"
      aria-checked={mode === 'metadataOnly'}
      class:active={mode === 'metadataOnly'}
      onclick={() => onmode('metadataOnly')}
      use:tooltip={'Skip AI entirely: byte-losslessly strip prompt/workflow/EXIF chunks from PNG, JPG, or WebP with zero pixel re-encoding (<2 ms).'}
    >
      <ShieldOff size={14} /> Metadata Only
    </button>
  </div>

  <div class="top-actions">
    <button
      class="header-button engine-badge"
      data-state={engineState}
      onclick={onengine}
      use:tooltip={engineHint}
    >
      <EngineLight state={engineState} label={engineLabel} />
    </button>

    <button
      class="icon-button"
      aria-label="Cycle theme"
      onclick={ontheme}
      use:tooltip={`Theme: ${theme === 'dark' ? 'Dark' : theme === 'neon' ? 'Neon Cyberpunk' : 'Light'} · Click to cycle`}
    >
      {#if theme === 'dark'}
        <Moon size={16} />
      {:else if theme === 'neon'}
        <Zap size={16} />
      {:else}
        <Sun size={16} />
      {/if}
    </button>

    <button
      class="header-button subtle"
      class:active={activeDrawer === 'history'}
      onclick={() => ondrawer('history')}
      use:tooltip={'Recent cutouts and stripped exports saved locally.'}
    >
      <History size={15} />
      {#if historyCount > 0}<span class="count">{historyCount}</span>{/if}
    </button>

    <button
      class="icon-button"
      aria-label="Help"
      class:active={activeDrawer === 'help'}
      onclick={() => ondrawer('help')}
      use:tooltip={'Searchable guide, halo-removal tips & keyboard shortcuts · F1'}
    >
      <CircleHelp size={17} />
    </button>

    <button
      class="icon-button"
      aria-label="Settings"
      class:active={activeDrawer === 'settings'}
      onclick={() => ondrawer('settings')}
      use:tooltip={'Appearance themes, GPU/VRAM engine setup, export defaults & About'}
    >
      <Settings2 size={17} />
    </button>
  </div>
</header>
