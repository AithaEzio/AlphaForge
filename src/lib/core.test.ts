import { describe, expect, it } from 'vitest';
import {
  EDGE_PRESETS,
  defaultExport,
  defaultFraming,
  defaultSettings,
  formatBytes,
  formatMs,
  isJpgAlphaWarningActive,
  mergeSettings,
  type AppSettings,
} from './types';
import { helpMatches, helpTopics } from './help';
import { nextBackdrop } from './shortcuts';
import { computeFitScale, zoomAroundPoint } from './zoom';
import { closingSeconds, idleForReminder } from './support';
import { handleExternalLink } from './externalLinks';

describe('AlphaForge core logic', () => {
  it('triggers JPG alpha warning only when transparent cutout is exported as JPG', () => {
    expect(isJpgAlphaWarningActive('removeBg', 'jpg', 'transparent')).toBe(true);
    expect(isJpgAlphaWarningActive('bgAndStripMeta', 'jpg', 'transparent')).toBe(true);
    expect(isJpgAlphaWarningActive('removeBg', 'jpg', 'solid')).toBe(false);
    expect(isJpgAlphaWarningActive('removeBg', 'png', 'transparent')).toBe(false);
    expect(isJpgAlphaWarningActive('removeBg', 'webp', 'transparent')).toBe(false);
    expect(isJpgAlphaWarningActive('removeBg', 'psd', 'transparent')).toBe(false);
    expect(isJpgAlphaWarningActive('metadataOnly', 'jpg', 'transparent')).toBe(false);
  });

  it('provides clean defaults matching lossless anime workflow', () => {
    const s = defaultSettings();
    expect(s.theme).toBe('dark');
    expect(s.mode).toBe('removeBg');
    expect(s.activeModel).toBe('hybrid');
    expect(s.previewQuality).toBe('native');
    expect(s.autoCloseNotices).toBe(true);
    expect(s.noticeDurationSecs).toBe(10);
    expect(s.export.format).toBe('png');
    expect(s.export.keepColorProfile).toBe(true);
    expect(s.refinement.defringeEnabled).toBe(true);
    expect(s.refinement.haloKiller).toBe(0.45);
    expect(s.refinement.cleanHaze).toBe(0.04);
    expect(s.refinement.removeIslands).toBe(0.3);
    expect(s.refinement.smartChoke).toBe(0);
    expect(s.refinement.guidedUpsample).toBe(true);
    expect(s.refinement.edgeReconstruct).toBe(0.7);
    expect(s.refinement.detailPreserve).toBe(0.75);
    expect(s.refinement.antiJag).toBe(0.55);
    expect(s.refinement.cutoutStrength).toBe(0);
    expect(s.refinement.inferenceQuality).toBe('hd-auto-tile');
    expect(s.refinement.flipEnsemble).toBe(false);

    // Deep-merging older partial settings never leaves new refinement fields undefined
    const upgraded = mergeSettings({
      theme: 'neon',
      refinement: { defringeEnabled: true, defringeStrength: 0.7 } as AppSettings['refinement'],
    });
    expect(upgraded.theme).toBe('neon');
    expect(upgraded.activeModel).toBe('hybrid');
    expect(upgraded.refinement.defringeStrength).toBe(0.7);
    expect(upgraded.refinement.haloKiller).toBe(0.45);
    expect(upgraded.refinement.cleanHaze).toBe(0.04);
    expect(upgraded.refinement.removeIslands).toBe(0.3);
    expect(upgraded.refinement.edgeReconstruct).toBe(0.7);
    expect(upgraded.refinement.detailPreserve).toBe(0.75);
    expect(upgraded.refinement.antiJag).toBe(0.55);
    expect(upgraded.refinement.cutoutStrength).toBe(0);
    expect(upgraded.refinement.inferenceQuality).toBe('hd-auto-tile');
    expect(EDGE_PRESETS.fineHair.patch.detailPreserve).toBe(0.95);
    expect(EDGE_PRESETS.rawModel.patch.edgeReconstruct).toBe(0);
    expect(defaultFraming().blurRadius).toBe(16);
    expect(defaultFraming().outlineWidth).toBe(0);
    expect(defaultExport().jpgQuality).toBe(95);
  });

  it('computes fit scale and cursor-anchored zoom without snapping pan at 100%', () => {
    expect(computeFitScale(1080, 1920, 948, 692)).toBeCloseTo(600 / 1920, 4);
    expect(computeFitScale(400, 400, 900, 700)).toBe(1);
    // Zooming out from 150% across 100% while panned must NEVER snap pan back to 0!
    const z1 = zoomAroundPoint(1.5, 120, -80, 1.0, 0, 0);
    expect(z1.scale).toBe(1.0);
    expect(z1.panX).toBeCloseTo(80, 4);
    expect(z1.panY).toBeCloseTo(-53.333, 2);
    // Zooming around an off-center cursor keeps that exact point pinned
    const z2 = zoomAroundPoint(1.0, 0, 0, 2.0, 100, -50);
    expect(z2.panX).toBeCloseTo(-100, 4);
    expect(z2.panY).toBeCloseTo(50, 4);
  });

  it('formats sizes and timings cleanly', () => {
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(2048)).toBe('2.0 KB');
    expect(formatBytes(15_470_513)).toBe('14.8 MB');
    expect(formatMs(185)).toBe('185 ms');
    expect(formatMs(1500)).toBe('1.50 s');
    expect(formatMs(null)).toBe('—');
  });

  it('cycles backdrops cleanly across all inspection modes', () => {
    expect(nextBackdrop('checkerDark')).toBe('checkerLight');
    expect(nextBackdrop('checkerLight')).toBe('black');
    expect(nextBackdrop('black')).toBe('white');
    expect(nextBackdrop('white')).toBe('green');
    expect(nextBackdrop('green')).toBe('custom');
    expect(nextBackdrop('custom')).toBe('maskGray');
    expect(nextBackdrop('maskGray')).toBe('maskRuby');
    expect(nextBackdrop('maskRuby')).toBe('edgeAudit');
    expect(nextBackdrop('edgeAudit')).toBe('checkerDark');
  });

  it('matches help topics across keywords', () => {
    expect(helpTopics.some((t) => helpMatches(t, 'metadata comfyui'))).toBe(true);
    expect(helpTopics.some((t) => helpMatches(t, 'jpg white'))).toBe(true);
    expect(helpTopics.some((t) => helpMatches(t, 'psd mask'))).toBe(true);
    expect(helpTopics.some((t) => helpMatches(t, 'refine studio magic wand'))).toBe(true);
    expect(helpTopics.some((t) => helpMatches(t, 'xyz-nonexistent-999'))).toBe(false);
  });

  it('enforces PoseSnap support dialog countdown and idle gating', () => {
    expect(closingSeconds(10_000, 5_100)).toBe(5);
    expect(closingSeconds(10_000, 10_000)).toBe(0);
    expect(closingSeconds(10_000, 12_000)).toBe(0);
    expect(idleForReminder(0, 4999, false, true)).toBe(false);
    expect(idleForReminder(0, 5000, false, true)).toBe(true);
    expect(idleForReminder(0, 10_000, true, true)).toBe(false);
    expect(idleForReminder(0, 10_000, false, false)).toBe(false);
  });

  it('intercepts only HTTPS links on desktop', async () => {
    const opened: string[] = [];
    const anchor = {
      href: 'https://ko-fi.com/aithaezio',
      hasAttribute: () => false,
    };
    const state = {
      defaultPrevented: false,
      button: 0,
      target: { closest: () => anchor },
      preventDefault() {
        state.defaultPrevented = true;
      },
    };
    await handleExternalLink(state as unknown as MouseEvent, true, async (u) => opened.push(u), () => {});
    expect(opened).toEqual(['https://ko-fi.com/aithaezio']);
    expect(state.defaultPrevented).toBe(true);
  });
});
