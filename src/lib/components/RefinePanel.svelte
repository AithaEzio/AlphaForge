<script lang="ts">
  import {
    Hand,
    Paintbrush,
    Eraser,
    WandSparkles,
    Sparkles,
    BoxSelect,
    Undo2,
    Redo2,
    RotateCcw,
    Check,
    X,
    Copy,
    Save,
    ChevronLeft,
    ChevronRight,
    Lasso,
    Square,
    MousePointer,
    UserCheck,
    Droplet,
    Droplets,
    Feather,
    Contrast,
    SlidersHorizontal,
    Crop,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import SliderControl from './SliderControl.svelte';
  import FramingSection from './FramingSection.svelte';
  import {
    defaultFraming,
    defaultRefinement,
    type DefringeSampleMode,
    type FramingSettings,
    type LoadedImageSummary,
    type ObjectShape,
    type ObjectSolver,
    type RefinementSettings,
    type SelectionTool,
    type ToolAction,
  } from '../types';

  let {
    item,
    refinement,
    framing,
    activeTool = $bindable<SelectionTool>('brush'),
    toolAction = $bindable<ToolAction>('erase'),
    effectiveAction,
    brushSize = $bindable(28),
    brushHardness = $bindable(0.75),
    brushOpacity = $bindable(1.0),
    wandTolerance = $bindable(24),
    wandContiguous = $bindable(true),
    wandAntiAlias = $bindable(true),
    wandRespectCutout = $bindable(true),
    wandSampleAvg = $bindable(true),
    wandExpand = $bindable(1.0),
    wandFeather = $bindable(1.0),
    wandSmartUnmix = $bindable(true),
    quickEdgeSnap = $bindable(0.65),
    quickAutoEnhance = $bindable(true),
    objectShape = $bindable<ObjectShape>('box'),
    objectSolver = $bindable<ObjectSolver>('grabcut'),
    softenSigma = $bindable(1.4),
    softenStrength = $bindable(0.75),
    softenHardness = $bindable(0.5),
    softenEdgeOnly = $bindable(true),
    softenStaircase = $bindable(false),
    refineEdgeStrength = $bindable(0.85),
    refineEdgeSearchRadius = $bindable(36),
    refineEdgeProtectInk = $bindable(true),
    defringeBrushStrength = $bindable(0.8),
    defringeSampleMode = $bindable<DefringeSampleMode>('auto'),
    defringeTargetHex = $bindable<string | null>(null),
    defringeDiscontiguous = $bindable(true),
    defringeProtectInk = $bindable(true),
    bgEraserEdgeOnly = $bindable(true),
    bgFade = $bindable(0.25),
    collapsed = $bindable(false),
    busy,
    engineReady,
    onundo,
    onredo,
    onclear,
    onkeepmain,
    onsoftencutedges,
    onerasebg,
    onrefinechange,
    onframingchange,
    onapply,
    ondiscard,
    oncopy,
    onsave,
  }: {
    item: LoadedImageSummary | null;
    refinement: RefinementSettings;
    framing: FramingSettings;
    activeTool: SelectionTool;
    toolAction: ToolAction;
    effectiveAction: ToolAction;
    brushSize: number;
    brushHardness: number;
    brushOpacity: number;
    wandTolerance: number;
    wandContiguous: boolean;
    wandAntiAlias: boolean;
    wandRespectCutout: boolean;
    wandSampleAvg: boolean;
    wandExpand: number;
    wandFeather: number;
    wandSmartUnmix: boolean;
    quickEdgeSnap: number;
    quickAutoEnhance: boolean;
    objectShape: ObjectShape;
    objectSolver: ObjectSolver;
    softenSigma: number;
    softenStrength: number;
    softenHardness: number;
    softenEdgeOnly: boolean;
    softenStaircase: boolean;
    refineEdgeStrength: number;
    refineEdgeSearchRadius: number;
    refineEdgeProtectInk: boolean;
    defringeBrushStrength: number;
    defringeSampleMode: DefringeSampleMode;
    defringeTargetHex: string | null;
    defringeDiscontiguous: boolean;
    defringeProtectInk: boolean;
    bgEraserEdgeOnly: boolean;
    bgFade: number;
    collapsed?: boolean;
    busy: boolean;
    engineReady: boolean;
    onundo: () => void;
    onredo: () => void;
    onclear: () => void;
    onkeepmain: () => void;
    onsoftencutedges: () => void;
    onerasebg: (hexColor: string) => void;
    onrefinechange: (next: RefinementSettings) => void;
    onframingchange: (next: FramingSettings) => void;
    onapply: () => void;
    ondiscard: () => void;
    oncopy: () => void;
    onsave: () => void;
  } = $props();

  let showQuickEdge = $state(false);
  let showFraming = $state(false);

  const refDefaults = defaultRefinement();
  const isKeepEraseTool = $derived(
    activeTool === 'brush' || activeTool === 'wand' || activeTool === 'quick' || activeTool === 'object'
  );

  const undo = $derived(
    item?.undoState ?? {
      canUndo: false,
      canRedo: false,
      undoCount: 0,
      redoCount: 0,
      undoLabel: null,
      redoLabel: null,
    }
  );

  function setRef<K extends keyof RefinementSettings>(key: K, value: RefinementSettings[K]) {
    onrefinechange({ ...refinement, [key]: value });
  }

  function resetToolGroup() {
    brushSize = 28;
    brushHardness = 0.75;
    brushOpacity = 1.0;
    wandTolerance = 24;
    wandContiguous = true;
    wandAntiAlias = true;
    wandRespectCutout = true;
    wandSampleAvg = true;
    wandExpand = 1.0;
    wandFeather = 1.0;
    wandSmartUnmix = true;
    quickEdgeSnap = 0.65;
    quickAutoEnhance = true;
    objectShape = 'box';
    objectSolver = 'grabcut';
    softenSigma = 1.4;
    softenStrength = 0.75;
    softenHardness = 0.5;
    softenEdgeOnly = true;
    softenStaircase = false;
    refineEdgeStrength = 0.85;
    refineEdgeSearchRadius = 36;
    refineEdgeProtectInk = true;
    defringeBrushStrength = 0.8;
    defringeSampleMode = 'auto';
    defringeTargetHex = null;
    defringeDiscontiguous = true;
    defringeProtectInk = true;
    bgFade = 0.25;
  }
</script>

<aside class="inspector refine-inspector" class:collapsed>
  {#if collapsed}
    <button
      class="inspector-rail"
      aria-label="Expand Refine Studio tools"
      onclick={() => (collapsed = false)}
      use:tooltip={'Expand 02 Refine Studio panel.'}
    >
      <ChevronLeft size={16} />
      <span class="inspector-rail-label">
        <b>02</b>
        Refine Studio
      </span>
    </button>
  {:else}
    <div class="panel-heading">
      <div>
        <span class="step-number">02</span>
        <h2>Refine Studio</h2>
      </div>
      <button
        class="icon-button"
        aria-label="Collapse Refine Studio panel"
        onclick={() => (collapsed = true)}
        use:tooltip={'Collapse panel to widen canvas.'}
      >
        <ChevronRight size={16} />
      </button>
    </div>

    <div class="inspector-body">
      <!-- History Bar: Undo / Redo / Clear -->
      <section class="inspector-section">
        <div class="section-title">
          <span>Edit History</span>
          <span class="history-meta">
            {#if undo.undoCount > 0}
              {undo.undoCount} {undo.undoCount === 1 ? 'edit' : 'edits'}
            {:else}
              Original matte
            {/if}
          </span>
        </div>

        <div class="seg-grid cols-3" style="margin-bottom: 6px;">
          <button
            class="seg-btn"
            disabled={busy || !undo.canUndo}
            onclick={onundo}
            use:tooltip={undo.undoLabel ? `Undo ${undo.undoLabel} · Ctrl+Z` : 'Undo last manual edit · Ctrl+Z'}
          >
            <Undo2 size={13} /> Undo
          </button>
          <button
            class="seg-btn"
            disabled={busy || !undo.canRedo}
            onclick={onredo}
            use:tooltip={undo.redoLabel ? `Redo ${undo.redoLabel} · Ctrl+Y` : 'Redo undone edit · Ctrl+Y'}
          >
            <Redo2 size={13} /> Redo
          </button>
          <button
            class="seg-btn"
            disabled={busy || undo.undoCount === 0}
            onclick={onclear}
            use:tooltip={'Clear all manual edits back to the raw AI matte (undoable via Ctrl+Z).'}
          >
            <RotateCcw size={12} /> Clear
          </button>
        </div>

        {#if undo.undoLabel}
          <p class="helper-copy" style="margin: 2px 0 0;">
            Last edit: <strong>{undo.undoLabel}</strong>
          </p>
        {/if}
      </section>

      <!-- Manual Selection & Masking Tool Picker -->
      <section class="inspector-section">
        <div class="section-title">
          <span>Selection &amp; Edge Tools</span>
          <button
            type="button"
            class="text-button"
            onclick={resetToolGroup}
            use:tooltip={'Reset all Selection, Edge Finishing Brush, and Ghost Fade settings to recommended defaults.'}
          >
            Reset
          </button>
        </div>

        <div class="tool-grid" role="radiogroup" aria-label="Refine Studio tools">
          <button
            class="tool-card"
            class:active={activeTool === 'pan'}
            onclick={() => (activeTool = 'pan')}
            use:tooltip={'Pan & inspect canvas without editing · H or Esc'}
          >
            <Hand size={14} />
            <span>Pan</span>
            <kbd>H</kbd>
          </button>
          <button
            class="tool-card"
            class:active={activeTool === 'brush'}
            onclick={() => (activeTool = 'brush')}
            use:tooltip={'Soft/hard manual Keep or Erase brush · B'}
          >
            <Paintbrush size={14} />
            <span>Brush</span>
            <kbd>B</kbd>
          </button>
          <button
            class="tool-card"
            class:active={activeTool === 'wand'}
            onclick={() => (activeTool = 'wand')}
            use:tooltip={'Oklab Magic Wand with Expand, Feather & Smart Hair Unmix · W'}
          >
            <WandSparkles size={14} />
            <span>Wand</span>
            <kbd>W</kbd>
          </button>
          <button
            class="tool-card"
            class:active={activeTool === 'quick'}
            onclick={() => (activeTool = 'quick')}
            use:tooltip={'Quick Selection: edge-snapping smart brush that stops cleanly at anime ink lines · Q'}
          >
            <Sparkles size={14} />
            <span>Quick</span>
            <kbd>Q</kbd>
          </button>
          <button
            class="tool-card"
            class:active={activeTool === 'object'}
            onclick={() => (activeTool = 'object')}
            use:tooltip={'Object Selection: 1-Click isolate/remove subjects, or Box/Lasso GrabCut / AI Re-Cut · O'}
          >
            <BoxSelect size={14} />
            <span>Object</span>
            <kbd>O</kbd>
          </button>
          <button
            class="tool-card soften"
            class:active={activeTool === 'soften'}
            onclick={() => (activeTool = 'soften')}
            use:tooltip={'Soften Edge Brush: smooths sharp/crispy Magic Wand edges while keeping solid interior bit-exact · U'}
          >
            <Droplets size={14} />
            <span>Soften</span>
            <kbd>U</kbd>
          </button>
          <button
            class="tool-card refineEdge"
            class:active={activeTool === 'refineEdge'}
            onclick={() => (activeTool = 'refineEdge')}
            use:tooltip={'Refine Edge Brush: Photoshop-style local hair matting that recovers fractional alpha & strips muddy rims · G'}
          >
            <Feather size={14} />
            <span>Refine</span>
            <kbd>G</kbd>
          </button>
          <button
            class="tool-card defringe"
            class:active={activeTool === 'defringe'}
            onclick={() => (activeTool = 'defringe')}
            use:tooltip={'Defringe Brush: erases dark/colored BG leftovers clinging to hair loops without touching clean hair or black ink · D'}
          >
            <Contrast size={14} />
            <span>Defringe</span>
            <kbd>D</kbd>
          </button>
        </div>

        {#if isKeepEraseTool}
          <div class="control-row" style="margin-top: 10px;">
            <div class="control-label">
              <span>Tool action</span>
              <span class="alt-hint">Hold <kbd>Alt</kbd> to flip</span>
            </div>
            <div class="seg-grid cols-2">
              <button
                class="seg-btn keep"
                class:active={effectiveAction === 'keep'}
                onclick={() => (toolAction = 'keep')}
                use:tooltip={'Keep / Restore subject pixels (green) · K'}
              >
                <Paintbrush size={12} /> Keep Subject
              </button>
              <button
                class="seg-btn erase"
                class:active={effectiveAction === 'erase'}
                onclick={() => (toolAction = 'erase')}
                use:tooltip={'Erase / Remove background pixels (red) · E'}
              >
                <Eraser size={12} /> Erase BG
              </button>
            </div>
          </div>
        {/if}

        <!-- Context-Sensitive Active Tool Settings -->
        {#if activeTool === 'brush'}
          <div class="tool-options">
            <SliderControl
              label="Brush size ([ ])"
              value={brushSize}
              defaultValue={28}
              min={4}
              max={160}
              step={2}
              display={`${brushSize} px`}
              defaultDisplay="28 px"
              hint="Brush radius in native image pixels. Use [ and ] keys to resize quickly."
              onchange={(v) => (brushSize = v)}
            />
            <SliderControl
              label="Hardness"
              value={brushHardness}
              defaultValue={0.75}
              min={0}
              max={1}
              step={0.05}
              display={`${Math.round(brushHardness * 100)}%`}
              defaultDisplay="75%"
              hint="Controls edge softness of brush strokes: 100% is a crisp cel edge, 0% is a soft airbrush."
              onchange={(v) => (brushHardness = v)}
            />
            <SliderControl
              label="Opacity"
              value={brushOpacity}
              defaultValue={1.0}
              min={0.1}
              max={1}
              step={0.05}
              display={`${Math.round(brushOpacity * 100)}%`}
              defaultDisplay="100%"
              hint="Strength per stroke. Lower opacity lets you build semi-transparent hair or veil transitions gradually."
              onchange={(v) => (brushOpacity = v)}
            />
          </div>
        {:else if activeTool === 'wand'}
          <div class="tool-options">
            <p class="helper-copy" style="margin: 0 0 8px;">
              Click a background pocket to flood-select, or <strong>click &amp; drag left/right</strong> to tune tolerance live.
            </p>
            <SliderControl
              label="Tolerance (Oklab)"
              value={wandTolerance}
              defaultValue={24}
              min={2}
              max={100}
              step={1}
              display={`${Math.round(wandTolerance)}%`}
              defaultDisplay="24%"
              hint="Perceptual Oklab color similarity radius (15–30% works great for shaded anime backgrounds)."
              onchange={(v) => (wandTolerance = v)}
            />
            <SliderControl
              label="Expand / Choke"
              value={wandExpand}
              defaultValue={1.0}
              min={-2}
              max={4}
              step={0.5}
              display={wandExpand > 0 ? `+${wandExpand.toFixed(1)} px` : `${wandExpand.toFixed(1)} px`}
              defaultDisplay="+1.0 px"
              hint="Expands the Magic Wand cut outward by 0.5–4 px to catch dark anti-aliased edge rims automatically, or contracts inward with negative values."
              onchange={(v) => (wandExpand = v)}
            />
            <SliderControl
              label="Edge feather"
              value={wandFeather}
              defaultValue={1.0}
              min={0}
              max={4}
              step={0.5}
              display={wandFeather <= 0.05 ? 'Off' : `${wandFeather.toFixed(1)} px`}
              defaultDisplay="1.0 px"
              hint="Applies a smooth Gaussian transition along the Magic Wand cut so edges never look crispy or pixelated."
              onchange={(v) => (wandFeather = v)}
            />
            <label class="check-row" use:tooltip={'Uses Linear-Light color-line unmixing along the Wand boundary to cleanly matte muddy brown/dark rims around blonde hair without eating solid ink.'}>
              <input type="checkbox" bind:checked={wandSmartUnmix} />
              <span>Smart hair / edge unmix</span>
            </label>
            <label class="check-row" use:tooltip={'Floods only connected pixels (4-connected so it never leaks diagonally through 1px anime ink lines).'}>
              <input type="checkbox" bind:checked={wandContiguous} />
              <span>Contiguous flood</span>
            </label>
            <label class="check-row" use:tooltip={'Softly anti-aliases the 1px boundary ring without leaking across thin lines.'}>
              <input type="checkbox" bind:checked={wandAntiAlias} />
              <span>Anti-alias edge</span>
            </label>
            <label class="check-row" use:tooltip={'Stops flood at already-transparent pixels (Erase) or opaque subject pixels (Keep).'}>
              <input type="checkbox" bind:checked={wandRespectCutout} />
              <span>Respect existing cutout</span>
            </label>
            <label class="check-row" use:tooltip={'Averages a 3×3 pixel patch under your cursor so AI dithering or JPEG noise never skews the color.'}>
              <input type="checkbox" bind:checked={wandSampleAvg} />
              <span>3×3 sample average</span>
            </label>
          </div>
        {:else if activeTool === 'quick'}
          <div class="tool-options">
            <p class="helper-copy" style="margin: 0 0 8px;">
              Paint across a hair strand or missed BG patch — geodesic flood auto-snaps cleanly to ink &amp; color edges.
            </p>
            <SliderControl
              label="Brush size ([ ])"
              value={brushSize}
              defaultValue={28}
              min={6}
              max={140}
              step={2}
              display={`${brushSize} px`}
              defaultDisplay="28 px"
              hint="Seed brush size for Quick Selection. Paint inside the region you want to Keep or Erase."
              onchange={(v) => (brushSize = v)}
            />
            <SliderControl
              label="Edge snap strength"
              value={quickEdgeSnap}
              defaultValue={0.65}
              min={0.1}
              max={1}
              step={0.05}
              display={`${Math.round(quickEdgeSnap * 100)}%`}
              defaultDisplay="65%"
              hint="Higher values stop tighter at subtle anime ink lines; lower values expand across broader shaded regions."
              onchange={(v) => (quickEdgeSnap = v)}
            />
            <label class="check-row" use:tooltip={'Runs an instant local Color Fast Guided Filter on the edited region for crisp sub-pixel edges.'}>
              <input type="checkbox" bind:checked={quickAutoEnhance} />
              <span>Auto-enhance edges</span>
            </label>
          </div>
        {:else if activeTool === 'object'}
          <div class="tool-options">
            <p class="helper-copy" style="margin: 0 0 8px;">
              {#if objectShape === 'click'}
                Click any disconnected subject to {effectiveAction === 'erase' ? 'remove it' : 'keep only it'} (Shift+Click adds back from AI matte; 10px soft halo intact).
              {:else}
                Drag a {objectShape === 'box' ? 'rectangle box' : 'freehand lasso'} around a missed subject part or stubborn BG block.
              {/if}
            </p>
            <div class="control-row">
              <span class="control-label">Selection shape</span>
              <div class="seg-grid cols-3">
                <button
                  class="seg-btn"
                  class:active={objectShape === 'click'}
                  onclick={() => (objectShape = 'click')}
                  use:tooltip={'1-Click Connected Subject Picker: Keep Only, Remove (Erase), or Shift+Click Add from base AI mask.'}
                >
                  <MousePointer size={12} /> Click
                </button>
                <button
                  class="seg-btn"
                  class:active={objectShape === 'box'}
                  onclick={() => (objectShape = 'box')}
                  use:tooltip={'Drag a rectangle marquee around the target object or BG patch.'}
                >
                  <Square size={12} /> Box
                </button>
                <button
                  class="seg-btn"
                  class:active={objectShape === 'lasso'}
                  onclick={() => (objectShape = 'lasso')}
                  use:tooltip={'Draw a freehand loop around curved or irregular regions.'}
                >
                  <Lasso size={12} /> Lasso
                </button>
              </div>
            </div>
            {#if objectShape !== 'click'}
              <div class="control-row">
                <span class="control-label">Extraction solver</span>
                <div class="seg-grid cols-2">
                  <button
                    class="seg-btn"
                    class:active={objectSolver === 'grabcut'}
                    onclick={() => (objectSolver = 'grabcut')}
                    use:tooltip={'Instant CPU SNIC + GMM + GrabCut (~40 ms). Great for props, BG blocks, and uniform regions.'}
                  >
                    Smart GrabCut
                  </button>
                  <button
                    class="seg-btn"
                    class:active={objectSolver === 'ai'}
                    disabled={!engineReady}
                    onclick={() => (objectSolver = 'ai')}
                    use:tooltip={engineReady
                      ? 'Zoomed 1024x1024 active AI Re-Cut on just this region — 4x-16x detail for small hands, hair, or faces!'
                      : 'Install an AI engine in Settings → Engine to use AI Re-Cut.'}
                  >
                    AI Re-Cut
                  </button>
                </div>
              </div>
            {/if}
          </div>
        {:else if activeTool === 'soften'}
          <div class="tool-options">
            <p class="helper-copy" style="margin: 0 0 8px;">
              Paint over sharp or jagged Magic Wand edges to anti-alias and smooth them — solid interior stays <strong>100% lossless</strong>.
            </p>
            <SliderControl
              label="Brush size ([ ])"
              value={brushSize}
              defaultValue={28}
              min={4}
              max={160}
              step={2}
              display={`${brushSize} px`}
              defaultDisplay="28 px"
              hint="Soften Edge brush radius in native image pixels. Use [ and ] keys to resize."
              onchange={(v) => (brushSize = v)}
            />
            <SliderControl
              label="Softness (blur)"
              value={softenSigma}
              defaultValue={1.4}
              min={0.6}
              max={4.0}
              step={0.2}
              display={`${softenSigma.toFixed(1)} px`}
              defaultDisplay="1.4 px"
              hint="Gaussian edge blur sigma (1.0–1.8 px creates crisp natural anti-aliasing; higher values give dreamy soft edges)."
              onchange={(v) => (softenSigma = v)}
            />
            <SliderControl
              label="Strength"
              value={softenStrength}
              defaultValue={0.75}
              min={0.1}
              max={1.0}
              step={0.05}
              display={`${Math.round(softenStrength * 100)}%`}
              defaultDisplay="75%"
              hint="Blend strength per stroke. Paint over the same edge again to soften further."
              onchange={(v) => (softenStrength = v)}
            />
            <SliderControl
              label="Hardness"
              value={softenHardness}
              defaultValue={0.5}
              min={0}
              max={1}
              step={0.05}
              display={`${Math.round(softenHardness * 100)}%`}
              defaultDisplay="50%"
              hint="Brush tip falloff from center to edge."
              onchange={(v) => (softenHardness = v)}
            />
            <label class="check-row" use:tooltip={'Restricts blurring strictly to the matte boundary band so solid opaque hair/skin pixels remain 100% bit-exact.'}>
              <input type="checkbox" bind:checked={softenEdgeOnly} />
              <span>Edge-only guard (lossless interior)</span>
            </label>
            <label class="check-row" use:tooltip={'Uses a smoothed Signed Distance Field to straighten harsh 1px diagonal staircase bites left by hard cuts.'}>
              <input type="checkbox" bind:checked={softenStaircase} />
              <span>Smooth jagged staircase AA</span>
            </label>
          </div>
        {:else if activeTool === 'refineEdge'}
          <div class="tool-options">
            <p class="helper-copy" style="margin: 0 0 8px;">
              Paint over hair loops, tips, and dark-brown rims — recovers true fractional alpha using Linear-RGB local sampling.
            </p>
            <SliderControl
              label="Brush size ([ ])"
              value={brushSize}
              defaultValue={28}
              min={6}
              max={160}
              step={2}
              display={`${brushSize} px`}
              defaultDisplay="28 px"
              hint="Unknown transition zone radius painted along hair & fur borders."
              onchange={(v) => (brushSize = v)}
            />
            <SliderControl
              label="Strength"
              value={refineEdgeStrength}
              defaultValue={0.85}
              min={0.2}
              max={1.0}
              step={0.05}
              display={`${Math.round(refineEdgeStrength * 100)}%`}
              defaultDisplay="85%"
              hint="Confidence-weighted blend toward the newly solved fractional hair alpha."
              onchange={(v) => (refineEdgeStrength = v)}
            />
            <SliderControl
              label="Search radius"
              value={refineEdgeSearchRadius}
              defaultValue={36}
              min={16}
              max={64}
              step={4}
              display={`${refineEdgeSearchRadius} px`}
              defaultDisplay="36 px"
              hint="8-ray local sampling reach to locate clean nearby foreground hair and background colors."
              onchange={(v) => (refineEdgeSearchRadius = v)}
            />
            <label class="check-row" use:tooltip={'Prevents authentic black or dark anime ink lines from being mistaken for dark background spill.'}>
              <input type="checkbox" bind:checked={refineEdgeProtectInk} />
              <span>Protect black anime ink</span>
            </label>
          </div>
        {:else if activeTool === 'defringe'}
          <div class="tool-options">
            <p class="helper-copy" style="margin: 0 0 8px;">
              Paint directly over stubborn dark or colored BG leftovers — erases only background-tinted spill while keeping hair intact.
            </p>
            <SliderControl
              label="Brush size ([ ])"
              value={brushSize}
              defaultValue={28}
              min={4}
              max={160}
              step={2}
              display={`${brushSize} px`}
              defaultDisplay="28 px"
              hint="Defringe Eraser radius in native image pixels."
              onchange={(v) => (brushSize = v)}
            />
            <SliderControl
              label="Strength"
              value={defringeBrushStrength}
              defaultValue={0.8}
              min={0.1}
              max={1.0}
              step={0.05}
              display={`${Math.round(defringeBrushStrength * 100)}%`}
              defaultDisplay="80%"
              hint="How aggressively background-colored rims and trapped pockets are attenuated per stroke."
              onchange={(v) => (defringeBrushStrength = v)}
            />
            <div class="control-row">
              <span class="control-label">BG color sample</span>
              <div class="seg-grid cols-3">
                <button
                  class="seg-btn"
                  class:active={defringeSampleMode === 'auto'}
                  onclick={() => (defringeSampleMode = 'auto')}
                  use:tooltip={'Automatically samples nearby transparent background pixels around every brushed rim.'}
                >
                  Auto
                </button>
                <button
                  class="seg-btn"
                  class:active={defringeSampleMode === 'seed'}
                  onclick={() => (defringeSampleMode = 'seed')}
                  use:tooltip={'Samples the exact pixel color where your stroke begins and strips that hue across the stroke.'}
                >
                  Seed
                </button>
                <button
                  class="seg-btn"
                  class:active={defringeSampleMode === 'swatch'}
                  onclick={() => (defringeSampleMode = 'swatch')}
                  use:tooltip={'Targets a specific auto-detected background swatch color (great for trapped dark pockets).'}
                >
                  Swatch
                </button>
              </div>
            </div>
            {#if defringeSampleMode === 'swatch' && item && item.bgSwatches.length > 0}
              <div class="bg-swatch-row" style="margin-bottom: 8px;">
                {#each item.bgSwatches as hex}
                  <button
                    type="button"
                    class="bg-swatch-chip"
                    class:active={(defringeTargetHex ?? item.bgSwatches[0]) === hex}
                    onclick={() => (defringeTargetHex = hex)}
                    use:tooltip={`Use ${hex} as the Defringe Brush target background color.`}
                  >
                    <span class="bg-swatch-dot" style="background: {hex};"></span>
                    <code>{hex}</code>
                  </button>
                {/each}
              </div>
            {/if}
            <label class="check-row" use:tooltip={'Allows erasing trapped dark pockets inside enclosed hair loops even when separated from the outer edge.'}>
              <input type="checkbox" bind:checked={defringeDiscontiguous} />
              <span>Discontiguous pockets</span>
            </label>
            <label class="check-row" use:tooltip={'Uses Dual-Space + Dark Luma protection so black anime outlines never fade.'}>
              <input type="checkbox" bind:checked={defringeProtectInk} />
              <span>Protect black anime ink</span>
            </label>
          </div>
        {/if}

        <div style="margin-top: 10px;">
          <SliderControl
            label="Original ghost fade"
            value={bgFade}
            defaultValue={0.25}
            min={0}
            max={0.8}
            step={0.05}
            display={`${Math.round(bgFade * 100)}%`}
            defaultDisplay="25%"
            hint="Faintly reveals the original image under transparency so you can see hidden hair strands or props while restoring."
            onchange={(v) => (bgFade = v)}
          />
        </div>
      </section>

      <!-- One-Click Cleanup Helpers -->
      <section class="inspector-section">
        <div class="section-title">
          <span><Droplet size={14} /> One-Click Cleanup</span>
        </div>

        {#if item && item.bgSwatches.length > 0}
          <div class="control-row">
            <div class="control-label">
              <span>Detected BG colors</span>
              <span class="alt-hint">Click to erase</span>
            </div>
            <div class="bg-swatch-row">
              {#each item.bgSwatches as hex}
                <button
                  class="bg-swatch-chip"
                  disabled={busy}
                  onclick={() => onerasebg(hex)}
                  use:tooltip={`Erase residual ${hex} background pixels (tolerance ${Math.round(wandTolerance)}%, undoable via Ctrl+Z).`}
                >
                  <span class="bg-swatch-dot" style="background: {hex};"></span>
                  <code>{hex}</code>
                </button>
              {/each}
            </div>
            <label class="check-row" style="margin-top: 6px; margin-bottom: 4px;" use:tooltip={'Limits swatch erase to a band near existing transparency so matching interior clothing colors stay safe.'}>
              <input type="checkbox" bind:checked={bgEraserEdgeOnly} />
              <span>Edge-band only (protect interior)</span>
            </label>
          </div>
        {/if}

        <div class="cleanup-stack">
          <button
            class="secondary wide"
            disabled={busy || !item?.hasCutout}
            onclick={onsoftencutedges}
            use:tooltip={'One-click anti-aliasing pass on sharp/crispy manual cut edges (Magic Wand / Brush) without touching untouched AI hair or opaque interior. Undoable via Ctrl+Z.'}
          >
            <Droplets size={14} /> Soften Cut Edges
          </button>
          <button
            class="secondary wide"
            disabled={busy || !item?.hasCutout}
            onclick={onkeepmain}
            use:tooltip={'Removes every disconnected background chunk and keeps only the primary subject (undoable via Ctrl+Z).'}
          >
            <UserCheck size={14} /> Keep Main Subject Only
          </button>
        </div>
      </section>

      <!-- Quick Edge & Halo Fine-Tune (Complete sliders + Reset + Full Tooltips!) -->
      <section class="inspector-section">
        <div class="accordion-head">
          <button
            type="button"
            class="section-toggle"
            onclick={() => (showQuickEdge = !showQuickEdge)}
            aria-expanded={showQuickEdge}
            use:tooltip={'Adjust Halo Killer, Clean Haze, Remove Islands, Smart Choke, Shift Edge, Feather, Smooth, and Alpha Contrast live inside Refine Studio.'}
          >
            <span><SlidersHorizontal size={13} /> Quick Edge &amp; Halo Fine-Tune</span>
            <ChevronRight size={14} class={showQuickEdge ? 'rot-90' : ''} />
          </button>
          {#if showQuickEdge}
            <button
              type="button"
              class="text-button"
              onclick={() =>
                onrefinechange({
                  ...defaultRefinement(),
                  aspectMode: refinement.aspectMode,
                })}
              use:tooltip={'Reset all Edge & Halo Fine-Tune sliders to recommended anime defaults.'}
            >
              Reset
            </button>
          {/if}
        </div>
        {#if showQuickEdge}
          <div style="margin-top: 10px;">
            <SliderControl
              label="Cutout strength"
              value={refinement.cutoutStrength}
              defaultValue={refDefaults.cutoutStrength}
              min={-100}
              max={100}
              step={5}
              display={refinement.cutoutStrength > 0 ? `+${refinement.cutoutStrength}` : refinement.cutoutStrength === 0 ? '0 (Neutral)' : `${refinement.cutoutStrength}`}
              defaultDisplay="0 (Neutral)"
              hint="Bipolar mask curve: negative recovers translucent wisps; positive trims fringes."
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
              hint="Stage-2 Linear Dual-Scale Guided edge reconstruction."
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
              hint="Shields fine 1-4px strands from smoothing."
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
              hint="SDF contour anti-jag & sub-pixel AA smoothing."
              onchange={(v) => setRef('antiJag', v)}
            />
            <SliderControl
              label="Defringe strength"
              value={refinement.defringeStrength}
              defaultValue={refDefaults.defringeStrength}
              min={0}
              max={1}
              step={0.05}
              display={`${Math.round(refinement.defringeStrength * 100)}%`}
              defaultDisplay={`${Math.round(refDefaults.defringeStrength * 100)}%`}
              hint="Forte 2021 Blur-Fusion color decontamination on semi-transparent hair & fringe pixels."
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
            <SliderControl
              label="Clean haze (noise floor)"
              value={refinement.cleanHaze}
              defaultValue={refDefaults.cleanHaze}
              min={0}
              max={0.2}
              step={0.01}
              display={refinement.cleanHaze <= 0.001 ? 'Off' : `${Math.round(refinement.cleanHaze * 100)}%`}
              defaultDisplay={`${Math.round(refDefaults.cleanHaze * 100)}%`}
              hint="Crushes faint 1–8/255 background ghosts to exact transparent and snaps solid subject pixels to 255."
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
              hint="Drops tiny disconnected background specks automatically while keeping anti-aliased hair edges smooth."
              onchange={(v) => setRef('removeIslands', v)}
            />
            <SliderControl
              label="Smart edge choke"
              value={refinement.smartChoke}
              defaultValue={refDefaults.smartChoke}
              min={0}
              max={1}
              step={0.05}
              display={refinement.smartChoke <= 0.01 ? 'Off' : `${Math.round(refinement.smartChoke * 100)}%`}
              defaultDisplay="Off"
              hint="Selectively trims outer boundary pixels perceptually closer to the local background without shrinking fine hair tips."
              onchange={(v) => setRef('smartChoke', v)}
            />
            <SliderControl
              label="Shift edge (−choke / +expand)"
              value={refinement.shiftEdge}
              defaultValue={refDefaults.shiftEdge}
              min={-5}
              max={5}
              step={0.25}
              display={refinement.shiftEdge > 0 ? `+${refinement.shiftEdge.toFixed(2)} px` : `${refinement.shiftEdge.toFixed(2)} px`}
              defaultDisplay="0.00 px"
              hint="Negative values pull halos inward; positive values expand the mask outward."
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
              hint="Softens the matte boundary transition."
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
              hint="Smooths jagged or staircase edge pixels."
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
              hint="Positive tightens edges toward crisp cel-cut; negative keeps softer glows."
              onchange={(v) => setRef('contrast', v)}
            />
          </div>
        {/if}
      </section>

      <!-- Framing & Background inside Refine Studio -->
      <section class="inspector-section">
        <div class="accordion-head">
          <button
            type="button"
            class="section-toggle"
            onclick={() => (showFraming = !showFraming)}
            aria-expanded={showFraming}
            use:tooltip={'Preview Solid/Blur backgrounds, Sticker Outline, and the live dashed Auto-Crop guide right inside Refine Studio.'}
          >
            <span><Crop size={13} /> Framing &amp; Background</span>
            <ChevronRight size={14} class={showFraming ? 'rot-90' : ''} />
          </button>
          {#if showFraming}
            <button
              type="button"
              class="text-button"
              onclick={() => onframingchange(defaultFraming())}
              use:tooltip={'Reset Auto-crop, margin, background fill, blur, and sticker outline to defaults.'}
            >
              Reset
            </button>
          {/if}
        </div>
        {#if showFraming}
          <div style="margin-top: 10px;">
            <FramingSection {item} {framing} inRefineStudio={true} showHeader={false} {onframingchange} />
          </div>
        {/if}
      </section>
    </div>

    <div class="inspector-footer">
      <div class="row" style="grid-template-columns: 1fr auto;">
        <button
          class="primary"
          disabled={busy}
          onclick={onapply}
          use:tooltip={'Accept all Refine Studio edits, update local session history, and return to Cutout Studio · R'}
        >
          <Check size={15} /> Apply &amp; Return
        </button>
        <button
          class="secondary discard-btn"
          disabled={busy}
          onclick={ondiscard}
          use:tooltip={'Discard all manual edits, edge tweaks, and framing changes made in this Refine Studio visit and return to Cutout Studio.'}
        >
          <X size={14} /> Discard
        </button>
      </div>
      <div class="row" style="grid-template-columns: 1fr 1fr;">
        <button
          class="secondary"
          disabled={busy || !item?.hasCutout}
          onclick={oncopy}
          use:tooltip={'Copy lossless transparent PNG directly · Ctrl+C'}
        >
          <Copy size={14} /> Copy
        </button>
        <button
          class="secondary"
          disabled={busy || !item?.hasCutout}
          onclick={onsave}
          use:tooltip={'Quick Save directly (honors Auto-Crop & Export settings) · Ctrl+S'}
        >
          <Save size={14} /> Save
        </button>
      </div>
    </div>
  {/if}
</aside>
