import type { BackdropMode } from './types';

export const BACKDROP_CYCLE: BackdropMode[] = [
  'checkerDark',
  'checkerLight',
  'black',
  'white',
  'green',
  'custom',
  'maskGray',
  'maskRuby',
  'edgeAudit',
];

export function nextBackdrop(current: BackdropMode): BackdropMode {
  const idx = BACKDROP_CYCLE.indexOf(current);
  return BACKDROP_CYCLE[(idx + 1) % BACKDROP_CYCLE.length];
}

export function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.matches('input,textarea,select,[contenteditable="true"]') ||
    Boolean(target.closest('[contenteditable="true"]'))
  );
}
