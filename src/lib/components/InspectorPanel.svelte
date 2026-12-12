<script lang="ts">
  import {
    Sparkles,
    WandSparkles,
    Download,
    ShieldOff,
    AlertTriangle,
    Play,
    Save,
    Copy,
    FolderOpen,
    Eye,
    Scissors,
    ChevronRight,
    ChevronLeft,
    SlidersHorizontal,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import SliderControl from './SliderControl.svelte';
  import FramingSection from './FramingSection.svelte';
  import {
    EDGE_PRESETS,
    defaultExport,
    defaultRefinement,
    isJpgAlphaWarningActive,
    formatBytes,
    type EdgePresetId,
    type ExportFormat,
    type ExportSettings,
    type FramingSettings,
    type InferenceQuality,
    type LoadedImageSummary,
    type ModelId,
    type OperationMode,
    type PngCompression,
    type RefinementSettings,
  } from '../types';

  let {
    item,
    mode,
    activeModel = 'hybrid',
    refinement,
    framing,
    exportCfg,
    collapsed = $bindable(false),
    busy,
    engineReady,
    onrefinechange,
    onframingchange,
    onexportchange,
    onselectmodel,
    onenterrefine,
    onprocess,
    onsave,
    onsaveas,
    oncopy,
    onpreviewwhite,
    onpickfolder,
  }: {
    item: LoadedImageSummary | null;
    mode: OperationMode;
    activeModel?: ModelId;
    refinement: RefinementSettings;
    framing: FramingSettings;
    exportCfg: ExportSettings;
    collapsed?: boolean;
    busy: boolean;
    engineReady: boolean;
    onrefinechange: (next: RefinementSettings) => void;
    onframingchange: (next: FramingSettings) => void;
    onexportchange: (next: ExportSettings) => void;
    onselectmodel?: (modelId: ModelId) => void;
    onenterrefine: () => void;
    onprocess: () => void;
    onsave: () => void;
    onsaveas: () => void;
    oncopy: () => void;
    onpreviewwhite: () => void;
    onpickfolder: () => void;
  } = $props();

  let showFineSliders = $state(false);
  const refDefaults = defaultRefinement();
  const expDefaults = defaultExport();

  const jpgAlphaWarning = $derived(
    isJpgAlphaWarningActive(mode, exportCfg.format, framing.background)
  );
  const canProcess = $derived(
    Boolean(item) && !busy && (mode === 'metadataOnly' || engineReady)
  );
  const canSave = $derived(
    Boolean(item) && !busy && (mode === 'metadataOnly' || Boolean(item?.hasCutout))
  );
  const manualEdits = $derived(item?.undoState?.undoCount ?? 0);
  const presetEntries = Object.entries(EDGE_PRESETS) as [
    EdgePresetId,
    (typeof EDGE_PRESETS)[EdgePresetId],
  ][];
  const activePreset = $derived.by<EdgePresetId | null>(() => {
    for (const [id, spec] of presetEntries) {
      const p = spec.patch;
      if (
        Math.abs((p.edgeReconstruct ?? 0) - refinement.edgeReconstruct) < 0.02 &&
        Math.abs((p.detailPreserve ?? 0) - refinement.detailPreserve) < 0.02 &&
        Math.abs((p.antiJag ?? 0) - refinement.antiJag) < 0.02 &&
        (p.cutoutStrength ?? 0) === refinement.cutoutStrength &&
        Math.abs((p.cleanHaze ?? 0) - refinement.cleanHaze) < 0.005
      ) {
        return id;
      }
    }
    return null;
  });
  const modelShortLabel = $derived(
    activeModel === 'hybrid'
      ? 'Hybrid Fuse'
      : activeModel === 'ben3-fp32'
        ? 'BEN3 FP32'
        : 'ToonOut'
  );

  function setRef<K extends keyof RefinementSettings>(key: K, value: RefinementSettings[K]) {
    onrefinechange({ ...refinement, [key]: value });
  }

  function setExp<K extends keyof ExportSettings>(key: K, value: ExportSettings[K]) {
    onexportchange({ ...exportCfg, [key]: value });
  }

  function resetFineEdgeSliders() {
    onrefinechange({
      ...refinement,
      shiftEdge: refDefaults.shiftEdge,
      feather: refDefaults.feather,
      smooth: refDefaults.smooth,
      contrast: refDefaults.contrast,
    });
  }

  function resetOutputGroup() {
    onexportchange({
      ...exportCfg,
      format: expDefaults.format,
      pngCompression: expDefaults.pngCompression,
      jpgQuality: expDefaults.jpgQuality,
      alsoSaveMask: expDefaults.alsoSaveMask,
      stripMetadata: mode === 'bgAndStripMeta' ? true : expDefaults.stripMetadata,
    });
  }
</script>

<aside class="inspector" class:collapsed>
  {#if collapsed}
    <button
      class="inspector-rail"
      aria-label={mode === 'metadataOnly' ? 'Expand Metadata Stripper' : 'Expand Refine & Export'}
      onclick={() => (collapsed = false)}
      use:tooltip={mode === 'metadataOnly' ? 'Expand 02 Metadata Stripper panel.' : 'Expand 02 Refine & Export panel.'}
    >
      <ChevronLeft size={16} />
      <span class="inspector-rail-label">
        <b>02</b>
        {mode === 'metadataOnly' ? 'Metadata Stripper' : 'Refine & Export'}
      </span>
    </button>
  {:else}
    <div class="panel-heading">
      <div>
        <span class="step-number">02</span>
        <h2>{mode === 'metadataOnly' ? 'Metadata Stripper' : 'Refine & Export'}</h2>
      </div>
      <button
        class="icon-button"
        aria-label="Collapse inspector"
        onclick={() => (collapsed = true)}
        use:tooltip={'Collapse panel to widen canvas.'}
      >
        <ChevronRight size={16} />
      </button>
    </div>
  {/if}

  {#if !collapsed}
    <div class="inspector-body">
      {#if mode === 'metadataOnly'}
        <!-- Streamlined Byte-Lossless Metadata Stripper Controls -->
        <section class="inspector-section">
          <div class="section-title">
            <span><ShieldOff size={14} /> Byte-Lossless Metadata Strip</span>
          </div>
          <p class="helper-copy" style="margin-top: 0;">
            Drops ComfyUI <code>prompt</code>, <code>workflow</code>, A1111 <code>parameters</code>, EXIF, XMP, and text comments at the container level.
            <strong>Image pixel data (<code>IDAT</code> / DCT / VP8L) is never decoded or re-encoded.</strong>
          </p>

          {#if item}
            <div class="fit-guide" style="margin: 12px 0;">
              <strong>Current image ({item.metadata.format.toUpperCase()})</strong>
              <p>
                {#if item.metadata.hasAnyMetadata}
                  Found <b>{item.metadata.entries.length}</b> metadata chunk(s) ({formatBytes(item.metadata.totalMetadataBytes)})
                  {#if item.metadata.sourceTag}· <b>{item.metadata.sourceTag}</b>{/if}.
                {:else}
                  No text/prompt/EXIF chunks detected — file is already clean.
                {/if}
              </p>
            </div>
          {/if}

          <label class="check-row" use:tooltip={'Keeps ICC color profile & sRGB chunks so anime colors stay identical across monitors.'}>
            <input
              type="checkbox"
              checked={exportCfg.keepColorProfile}
              onchange={(e) => setExp('keepColorProfile', e.currentTarget.checked)}
            />
            <span>
              Keep ICC color profile (<code>iCCP</code> / <code>sRGB</code>)
              <small>Strips prompts/EXIF while preserving accurate color management.</small>
            </span>
          </label>
        </section>

        <section class="inspector-section">
          <div class="section-title">
            <span><Download size={14} /> Output Naming &amp; Folder</span>
            <button
              type="button"
              class="text-button"
              onclick={() =>
                onexportchange({
                  ...exportCfg,
                  metadataOnlyTemplate: expDefaults.metadataOnlyTemplate,
                  outputDir: '',
                })}
              use:tooltip={'Reset metadata-strip filename template and output folder to defaults.'}
            >
              Reset
            </button>
          </div>
          <div class="control-row">
            <label class="control-label" for="meta-tpl">Filename template</label>
            <input
              id="meta-tpl"
              type="text"
              value={exportCfg.metadataOnlyTemplate}
              onchange={(e) => setExp('metadataOnlyTemplate', e.currentTarget.value)}
              use:tooltip={'Keeps original file extension (.png, .jpg, .webp) for byte-exact stripping.'}
            />
          </div>
          <div class="control-row">
            <label class="control-label" for="meta-out">Output folder (blank = beside source)</label>
            <div style="display: flex; gap: 6px;">
              <input
                id="meta-out"
                type="text"
                value={exportCfg.outputDir}
                placeholder="Same folder as source"
                onchange={(e) => setExp('outputDir', e.currentTarget.value)}
                use:tooltip={'Destination folder for stripped files. Leave blank to save beside the source image.'}
              />
              <button
                class="secondary"
                style="min-height: 33px; padding: 0 9px;"
                onclick={onpickfolder}
                use:tooltip={'Pick an output directory.'}
              >
                <FolderOpen size={14} />
              </button>
            </div>
          </div>
        </section>
      {:else}
        <!-- Quick Model & Quality Bar -->
        <section class="inspector-section">
          <div class="section-title">
            <span><Scissors size={14} /> AI Model &amp; Quality</span>
          </div>
          <div class="quick-model-bar">
            <div class="q-row">
              <select
                aria-label="Active AI model"
                value={activeModel}
                disabled={busy}
                onchange={(e) => onselectmodel?.(e.currentTarget.value as ModelId)}
                use:tooltip={'Switch AI matting model. Hybrid Fuse (BEN3 + ToonOut) is the recommended default.'}
              >
                <option value="hybrid">Hybrid Fuse</option>
                <option value="ben3-fp32">BEN3 FP32</option>
                <option value="toonout">ToonOut</option>
              </select>
              <select
                aria-label="Inference tiling quality"
                value={refinement.inferenceQuality}
                disabled={busy}
                onchange={(e) =>
                  setRef('inferenceQuality', e.currentTarget.value as InferenceQuality)}
                use:tooltip={'HD Auto-Tile combines a full-image pass with 1:1 overlapping tiles to keep hair strands sharp on tall/HD images.'}
              >
                <option value="hd-auto-tile">HD Auto-Tile</option>
                <option value="standard">Standard 1024</option>
                <option value="ultra-tile">Ultra Tile</option>
              </select>
            </div>
            <label
              class="check-row"
              style="margin: 2px 0 0; font-size: 11px;"
              use:tooltip={'2x Flip Ensemble: averages normal + horizontally flipped pass for cleaner asymmetric hair tips.'}
            >
              <input
                type="checkbox"
                checked={refinement.flipEnsemble}
                onchange={(e) => setRef('flipEnsemble', e.currentTarget.checked)}
              />
              <span>2x Flip Ensemble (TTA)</span>
            </label>
          </div>

          <button
            class="refine-entry-card"
            disabled={!item?.hasCutout || busy}
            onclick={onenterrefine}
            use:tooltip={item?.hasCutout
              ? 'Open Refine Studio for Brush, Magic Wand, Quick Select, Object Selection, Detected BG Eraser, Framing & Undo/Redo · R'
              : 'Run Remove Background first to unlock manual Refine Studio.'}
          >
            <span class="refine-entry-icon">
              <WandSparkles size={17} />
            </span>
            <span class="refine-entry-copy">
              <strong>
                Enter Refine Studio
                {#if manualEdits > 0}
                  <span class="edit-pill">{manualEdits} {manualEdits === 1 ? 'edit' : 'edits'}</span>
                {/if}
              </strong>
              <small>Brush · Magic Wand · Quick &amp; Object Select · Undo</small>
            </span>
            <ChevronRight size={15} />
          </button>
        </section>

        <!-- Auto Cleanup & Edge Quality -->
        <section class="inspector-section">
          <div class="section-title">
            <span><Sparkles size={14} /> Edge Presets &amp; Reconstruction</span>
            <button
              type="button"
              class="text-button"
              onclick={() =>
                onrefinechange({
                  ...defaultRefinement(),
                  aspectMode: refinement.aspectMode,
                  inferenceQuality: refinement.inferenceQuality,
                  flipEnsemble: refinement.flipEnsemble,
                })}
              use:tooltip={'Reset all Stage-2 Reconstruction, Bipolar Strength, Halo Killer, and Fine Edge sliders to Anime Render defaults.'}
            >
              Reset
            </button>
          </div>

          <div class="preset-row" role="group" aria-label="Anime edge presets">
            {#each presetEntries as [id, spec]}
              <button
                type="button"
                class="preset-pill"
                class:active={activePreset === id}
                onclick={() => onrefinechange({ ...refinement, ...spec.patch })}
                use:tooltip={spec.hint}
              >
                {spec.label}
              </button>
            {/each}
          </div>

          <SliderControl
            label="Cutout strength"
            value={refinement.cutoutStrength}
            defaultValue={refDefaults.cutoutStrength}
            min={-100}
            max={100}
            step={5}
            display={refinement.cutoutStrength > 0 ? `+${refinement.cutoutStrength}` : refinement.cutoutStrength === 0 ? '0 (Neutral)' : `${refinement.cutoutStrength}`}
            defaultDisplay="0 (Neutral)"
            hint="Bipolar mask curve: negative recovers delicate translucent strands; positive trims stubborn fringes."
            onchange={(v) => setRef('cutoutStrength', v)}
          />

          <SliderControl
            label="Edge reconstruction"
            value={refinement.edgeReconstruct}
            defaultValue={refDefaults.edgeReconstruct}
            min={0}
            max={1}
            step={0.05}
            display={refinement.edgeReconstruct <= 0.01 ? 'Off' : `${Math.round(refinement.edgeReconstruct * 100)}%`}
            defaultDisplay={`${Math.round(refDefaults.edgeReconstruct * 100)}%`}
            hint="Stage-2 full-resolution linear dual-scale guided edge reconstruction (cures BEN3 jagged/harsh borders)."
            onchange={(v) => setRef('edgeReconstruct', v)}
          />

          <SliderControl
            label="Hair & detail protect"
            value={refinement.detailPreserve}
            defaultValue={refDefaults.detailPreserve}
            min={0}
            max={1}
            step={0.05}
            display={`${Math.round(refinement.detailPreserve * 100)}%`}
            defaultDisplay={`${Math.round(refDefaults.detailPreserve * 100)}%`}
            hint="Shields 1-4px fine anime hair wisps, eyelashes, and ribbons from contour smoothing."
            onchange={(v) => setRef('detailPreserve', v)}
          />

          <SliderControl
            label="Anti-jag smoothing"
            value={refinement.antiJag}
            defaultValue={refDefaults.antiJag}
            min={0}
            max={1}
            step={0.05}
            display={refinement.antiJag <= 0.01 ? 'Off' : `${Math.round(refinement.antiJag * 100)}%`}
            defaultDisplay={`${Math.round(refDefaults.antiJag * 100)}%`}
            hint="SDF contour fairing & sub-pixel AA that turns staircase matte cliffs into silky vectors."
            onchange={(v) => setRef('antiJag', v)}
          />

          <label class="check-row" use:tooltip={'Forte 2021 Blur-Fusion + Halo Killer v2 removes background color bleed on hair & rims while keeping deep opaque subject pixels bit-exact.'}>
            <input
              type="checkbox"
              checked={refinement.defringeEnabled}
              onchange={(e) => setRef('defringeEnabled', e.currentTarget.checked)}
            />
            <span>
              Decontaminate colors (FFCE)
              <small>Kills hair &amp; rim halos; interior stays bit-exact.</small>
            </span>
          </label>

          {#if refinement.defringeEnabled}
            <SliderControl
              label="Defringe strength"
              value={refinement.defringeStrength}
              defaultValue={refDefaults.defringeStrength}
              min={0}
              max={1}
              step={0.05}
              display={`${Math.round(refinement.defringeStrength * 100)}%`}
              defaultDisplay={`${Math.round(refDefaults.defringeStrength * 100)}%`}
              hint="Foreground color estimation blend on semi-transparent hair & fringe pixels."
              onchange={(v) => setRef('defringeStrength', v)}
            />

            <SliderControl
              label="Halo killer (outer rim)"
              value={refinement.haloKiller}
              defaultValue={refDefaults.haloKiller}
              min={0}
              max={1}
              step={0.05}
              display={`${Math.round(refinement.haloKiller * 100)}%`}
              defaultDisplay={`${Math.round(refDefaults.haloKiller * 100)}%`}
              hint="Strips dark/colored background spill on the outer 1–2 px rim while protecting black anime ink outlines."
              onchange={(v) => setRef('haloKiller', v)}
            />
          {/if}

          <SliderControl
            label="Clean haze (noise floor)"
            value={refinement.cleanHaze}
            defaultValue={refDefaults.cleanHaze}
            min={0}
            max={0.2}
            step={0.01}
            display={refinement.cleanHaze <= 0.001 ? 'Off' : `${Math.round(refinement.cleanHaze * 100)}%`}
            defaultDisplay={`${Math.round(refDefaults.cleanHaze * 100)}%`}
            hint="Default 3% ON. Crushes faint 1–8/255 background ghosts to exact transparent and snaps solid interiors to 255."
            onchange={(v) => setRef('cleanHaze', v)}
          />

          <SliderControl
            label="Remove stray islands"
            value={refinement.removeIslands}
            defaultValue={refDefaults.removeIslands}
            min={0}
            max={5}
            step={0.1}
            display={refinement.removeIslands <= 0.01 ? 'Off' : `< ${refinement.removeIslands.toFixed(1)}%`}
            defaultDisplay={`< ${refDefaults.removeIslands.toFixed(1)}%`}
            hint="Default 0.3% ON. Drops tiny disconnected floating background specks while keeping anti-aliased hair edges smooth."
            onchange={(v) => setRef('removeIslands', v)}
          />

          <SliderControl
            label="Smart color edge choke"
            value={refinement.smartChoke}
            defaultValue={refDefaults.smartChoke}
            min={0}
            max={1}
            step={0.05}
            display={refinement.smartChoke <= 0.01 ? 'Off' : `${Math.round(refinement.smartChoke * 100)}%`}
            defaultDisplay="Off"
            hint="Selectively trims outer boundary pixels matching the local background color without shrinking true hair tips."
            onchange={(v) => setRef('smartChoke', v)}
          />

          <label class="check-row" use:tooltip={'Uses full-resolution RGB ink lines as a guide to sharpen the matte cleanly onto anime lineart.'}>
            <input
              type="checkbox"
              checked={refinement.guidedUpsample}
              onchange={(e) => setRef('guidedUpsample', e.currentTarget.checked)}
            />
            <span>
              Guided line-snap upsample
              <small>Snaps matte edges cleanly onto crisp anime lineart.</small>
            </span>
          </label>

          <div class="accordion-head" style="margin-top: 4px;">
            <button
              type="button"
              class="section-toggle"
              onclick={() => (showFineSliders = !showFineSliders)}
              aria-expanded={showFineSliders}
              use:tooltip={'Expand or collapse Shift Edge, Feather, Smooth, and Alpha Contrast sliders.'}
            >
              <span><SlidersHorizontal size={12} /> Fine Edge Sliders (Shift · Feather)</span>
              <ChevronRight size={13} class={showFineSliders ? 'rot-90' : ''} />
            </button>
            {#if showFineSliders}
              <button
                type="button"
                class="text-button"
                onclick={resetFineEdgeSliders}
                use:tooltip={'Reset Shift Edge, Feather, Smooth, and Alpha Contrast to neutral defaults.'}
              >
                Reset
              </button>
            {/if}
          </div>

          {#if showFineSliders}
            <div style="margin-top: 10px;">
              <SliderControl
                label="Shift edge (−choke / +expand)"
                value={refinement.shiftEdge}
                defaultValue={refDefaults.shiftEdge}
                min={-5}
                max={5}
                step={0.25}
                display={refinement.shiftEdge > 0 ? `+${refinement.shiftEdge.toFixed(2)} px` : `${refinement.shiftEdge.toFixed(2)} px`}
                defaultDisplay="0.00 px"
                hint="Negative values (−0.5 to −2 px) pull halos inward; positive values expand outward into the background."
                onchange={(v) => setRef('shiftEdge', v)}
              />

              <SliderControl
                label="Feather"
                value={refinement.feather}
                defaultValue={refDefaults.feather}
                min={0}
                max={10}
                step={0.5}
                display={`${refinement.feather.toFixed(1)} px`}
                defaultDisplay="0.0 px"
                hint="Softens the matte edge transition."
                onchange={(v) => setRef('feather', v)}
              />

              <SliderControl
                label="Smooth"
                value={refinement.smooth}
                defaultValue={refDefaults.smooth}
                min={0}
                max={5}
                step={1}
                display={`${refinement.smooth}`}
                defaultDisplay="0"
                hint="Smooths jagged or staircase edge pixels along the mask boundary."
                onchange={(v) => setRef('smooth', v)}
              />

              <SliderControl
                label="Alpha contrast"
                value={refinement.contrast}
                defaultValue={refDefaults.contrast}
                min={-0.5}
                max={1}
                step={0.05}
                display={`${Math.round(refinement.contrast * 100)}%`}
                defaultDisplay="0%"
                hint="Positive tightens soft edges toward crisp cel-cut; negative preserves softer glows."
                onchange={(v) => setRef('contrast', v)}
              />
            </div>
          {/if}
        </section>

        <!-- Framing & Background (shared with Refine Studio!) -->
        <section class="inspector-section">
          <FramingSection {item} {framing} {onframingchange} />
        </section>

        <!-- Output Format & Metadata -->
        <section class="inspector-section">
          <div class="section-title">
            <span><Download size={14} /> Output &amp; Metadata</span>
            <button
              type="button"
              class="text-button"
              onclick={resetOutputGroup}
              use:tooltip={'Reset export format, compression, quality, and mask options to defaults (PNG Fast).'}
            >
              Reset
            </button>
          </div>

          <div class="control-row">
            <span class="control-label">Export format</span>
            <div class="seg-grid cols-4">
              {#each [['png', 'PNG'], ['webp', 'WebP'], ['jpg', 'JPG'], ['psd', 'PSD']] as [fmt, label]}
                <button
                  class="seg-btn"
                  class:active={exportCfg.format === fmt}
                  onclick={() => setExp('format', fmt as ExportFormat)}
                  use:tooltip={fmt === 'png'
                    ? '32-bit Lossless PNG with full alpha transparency (Default).'
                    : fmt === 'webp'
                      ? '32-bit Lossless RGBA WebP with smaller file size.'
                      : fmt === 'jpg'
                        ? 'High-quality JPEG. Note: JPG does not support alpha (transparent areas flatten to white BG).'
                        : 'Non-Destructive Masked PSD: untouched original RGB layer + editable User Layer Mask for Photoshop/CSP/Krita.'}
                >
                  {label}
                </button>
              {/each}
            </div>
          </div>

          {#if jpgAlphaWarning}
            <div class="alpha-warning" role="alert">
              <AlertTriangle size={16} />
              <div>
                <strong>JPG does not support alpha transparency.</strong>
                Transparent background areas will be shown as a <strong>white background (#FFFFFF)</strong> on export. Switch to PNG, WebP, or PSD to keep transparency.
                <div>
                  <button
                    class="inline-btn"
                    onclick={onpreviewwhite}
                    use:tooltip={'Switch the canvas backdrop to pure white so you can preview how the JPG export will look.'}
                  >
                    <Eye size={12} /> Preview on White (B)
                  </button>
                </div>
              </div>
            </div>
          {/if}

          {#if exportCfg.format === 'png'}
            <div class="control-row">
              <label class="control-label" for="png-comp">PNG compression</label>
              <select
                id="png-comp"
                value={exportCfg.pngCompression}
                onchange={(e) => setExp('pngCompression', e.currentTarget.value as PngCompression)}
                use:tooltip={'Choose Fast for instant lossless PNG export, or Smallest to run oxipng --alpha for smaller lossless files.'}
              >
                <option value="fast">Lossless Fast (Instant export)</option>
                <option value="smallest">Lossless Smallest (oxipng --alpha)</option>
              </select>
            </div>
          {:else if exportCfg.format === 'jpg'}
            <SliderControl
              label="JPEG quality"
              value={exportCfg.jpgQuality}
              defaultValue={expDefaults.jpgQuality}
              min={70}
              max={100}
              step={1}
              display={`${exportCfg.jpgQuality}%`}
              defaultDisplay={`${expDefaults.jpgQuality}%`}
              hint="JPEG encoding quality (higher = sharper anime lineart and larger file size)."
              onchange={(v) => setExp('jpgQuality', v)}
            />
          {:else if exportCfg.format === 'psd'}
            <p class="helper-copy">
              Writes untouched native RGB on layer <b>Subject</b> plus an editable <b>Layer Mask</b> (compatible with Photoshop, Clip Studio Paint, Krita, and Affinity Photo).
            </p>
          {/if}

          <label
            class="check-row"
            use:tooltip={'When checked, prompt/workflow/EXIF chunks are stripped from exported cutouts. Always on in BG + Strip Meta mode.'}
          >
            <input
              type="checkbox"
              checked={mode === 'bgAndStripMeta' || exportCfg.stripMetadata}
              disabled={mode === 'bgAndStripMeta'}
              onchange={(e) => setExp('stripMetadata', e.currentTarget.checked)}
            />
            <span>
              Strip prompt &amp; workflow metadata
              <small>{mode === 'bgAndStripMeta' ? 'Active via BG + Strip Meta mode.' : 'Removes ComfyUI/A1111/EXIF chunks.'}</small>
            </span>
          </label>

          <label class="check-row" use:tooltip={'Also writes a companion {name}_mask.png 8-bit grayscale alpha file.'}>
            <input
              type="checkbox"
              checked={exportCfg.alsoSaveMask}
              onchange={(e) => setExp('alsoSaveMask', e.currentTarget.checked)}
            />
            <span>Also save grayscale Mask PNG</span>
          </label>
        </section>
      {/if}
    </div>

    <div class="inspector-footer">
      {#if mode === 'metadataOnly'}
        <button
          class="primary wide"
          disabled={!canProcess}
          onclick={onsave}
          use:tooltip={'Strip metadata chunks byte-losslessly and save immediately · Ctrl+Enter'}
        >
          <ShieldOff size={15} /> Strip Metadata &amp; Save
        </button>
      {:else}
        <button
          class="primary wide"
          disabled={!canProcess}
          onclick={onprocess}
          use:tooltip={!engineReady
            ? `Install ${modelShortLabel} in Settings → Engine first.`
            : `Run ${modelShortLabel} background removal locally on GPU/CPU · Ctrl+Enter`}
        >
          <Scissors size={15} />
          {item?.hasCutout ? `Re-run ${modelShortLabel}` : 'Remove Background'}
        </button>
        <div class="row">
          <button
            class="secondary"
            disabled={!canSave}
            onclick={oncopy}
            use:tooltip={'Copy lossless transparent PNG to Windows clipboard · Ctrl+C'}
          >
            <Copy size={14} /> Copy
          </button>
          <button
            class="secondary"
            disabled={!canSave}
            onclick={onsave}
            use:tooltip={'Save using current export format & folder rules · Ctrl+S'}
          >
            <Save size={14} /> Save
          </button>
          <button
            class="secondary"
            disabled={!canSave}
            onclick={onsaveas}
            use:tooltip={'Choose an explicit destination file path.'}
          >
            <Play size={13} /> Save As
          </button>
        </div>
      {/if}
    </div>
  {/if}
</aside>
