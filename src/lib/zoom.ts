/** Pure Photoshop-style cursor-anchored zoom & fit calculations. */

export function computeFitScale(
  imgW: number,
  imgH: number,
  viewW: number,
  viewH: number,
  padX = 48,
  padY = 92
): number {
  if (imgW <= 0 || imgH <= 0 || viewW <= padX || viewH <= padY) return 1;
  return Math.min((viewW - padX) / imgW, (viewH - padY) / imgH, 1);
}

/**
 * Computes the next pan offset when zooming around a cursor point relative to viewport center.
 * Never snaps pan back to center when crossing 100%.
 */
export function zoomAroundPoint(
  currentScale: number,
  panX: number,
  panY: number,
  nextScale: number,
  cursorFromCenterX: number,
  cursorFromCenterY: number
): { scale: number; panX: number; panY: number } {
  const clamped = Math.max(0.05, Math.min(16, nextScale));
  const ratio = clamped / Math.max(currentScale, 0.0001);
  return {
    scale: clamped,
    panX: cursorFromCenterX - (cursorFromCenterX - panX) * ratio,
    panY: cursorFromCenterY - (cursorFromCenterY - panY) * ratio,
  };
}
