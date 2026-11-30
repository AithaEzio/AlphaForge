//! Compact, memory-bounded Undo / Redo history for full-resolution touch-up & selection masks.
//!
//! Uses self-inverse Dirty-Rect XOR deltas (`old ^ new`) compressed with PackBits RLE:
//! - One compressed buffer serves BOTH Undo and Redo (`a ^ (a ^ b) == b`).
//! - Unchanged pixels inside the dirty bounding box XOR to `0x00` and compress 50x–200x.
//! - Even "Clear All Edits" is recorded as an undoable step (`Ctrl+Z` recovers everything).

use serde::Serialize;
use std::collections::VecDeque;

pub const DEFAULT_MAX_STEPS: usize = 50;
pub const DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024; // 64 MB hard cap

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UndoState {
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_count: usize,
    pub redo_count: usize,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
}

#[derive(Clone)]
struct MaskUndoStep {
    label: String,
    rect: DirtyRect,
    xor_rle: Vec<u8>,
    byte_size: usize,
}

#[derive(Clone)]
pub struct MaskHistory {
    undo_stack: VecDeque<MaskUndoStep>,
    redo_stack: Vec<MaskUndoStep>,
    total_bytes: usize,
    max_steps: usize,
    max_bytes: usize,
}

impl Default for MaskHistory {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_STEPS, DEFAULT_MAX_BYTES)
    }
}

impl MaskHistory {
    pub fn new(max_steps: usize, max_bytes: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            total_bytes: 0,
            max_steps: max_steps.max(1),
            max_bytes: max_bytes.max(1024),
        }
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.total_bytes = 0;
    }

    pub fn state(&self) -> UndoState {
        UndoState {
            can_undo: !self.undo_stack.is_empty(),
            can_redo: !self.redo_stack.is_empty(),
            undo_count: self.undo_stack.len(),
            redo_count: self.redo_stack.len(),
            undo_label: self.undo_stack.back().map(|s| s.label.clone()),
            redo_label: self.redo_stack.last().map(|s| s.label.clone()),
        }
    }

    /// Computes tight dirty bounding box of `before` vs `after` and records one compressed XOR step.
    /// Returns `false` if no pixels changed (no-op edits never pollute undo history).
    pub fn record_diff(
        &mut self,
        label: impl Into<String>,
        before: &[i8],
        after: &[i8],
        img_w: usize,
        img_h: usize,
    ) -> bool {
        let n = img_w * img_h;
        if before.len() != n || after.len() != n || n == 0 {
            return false;
        }

        let mut min_x = img_w;
        let mut min_y = img_h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut changed = false;

        for y in 0..img_h {
            let row = y * img_w;
            for x in 0..img_w {
                let idx = row + x;
                if before[idx] != after[idx] {
                    changed = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }

        if !changed {
            return false;
        }

        let rect = DirtyRect {
            x: min_x,
            y: min_y,
            w: max_x - min_x + 1,
            h: max_y - min_y + 1,
        };

        let mut raw_xor = Vec::with_capacity(rect.w * rect.h);
        for y in rect.y..rect.y + rect.h {
            let row = y * img_w + rect.x;
            for x in 0..rect.w {
                let idx = row + x;
                raw_xor.push((before[idx] as u8) ^ (after[idx] as u8));
            }
        }

        let xor_rle = packbits_encode(&raw_xor);
        let label = label.into();
        let byte_size = xor_rle.len() + label.len() + 64;

        // Discard obsolete redo branch on new mutation
        for evicted in self.redo_stack.drain(..) {
            self.total_bytes = self.total_bytes.saturating_sub(evicted.byte_size);
        }

        self.total_bytes += byte_size;
        self.undo_stack.push_back(MaskUndoStep {
            label,
            rect,
            xor_rle,
            byte_size,
        });

        // Enforce step & byte budget by evicting oldest undo steps (keep at least the newest step)
        while self.undo_stack.len() > self.max_steps
            || (self.total_bytes > self.max_bytes && self.undo_stack.len() > 1)
        {
            if let Some(old) = self.undo_stack.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.byte_size);
            } else {
                break;
            }
        }
        true
    }

    /// Reverts the most recent mask edit in-place and returns its label.
    pub fn undo(&mut self, delta: &mut [i8], img_w: usize) -> Option<String> {
        let step = self.undo_stack.pop_back()?;
        let label = step.label.clone();
        apply_xor_rle(delta, img_w, step.rect, &step.xor_rle);
        self.redo_stack.push(step);
        Some(label)
    }

    /// Re-applies the most recently undone mask edit in-place and returns its label.
    pub fn redo(&mut self, delta: &mut [i8], img_w: usize) -> Option<String> {
        let step = self.redo_stack.pop()?;
        let label = step.label.clone();
        apply_xor_rle(delta, img_w, step.rect, &step.xor_rle);
        self.undo_stack.push_back(step);
        Some(label)
    }
}

/// Standard PackBits RLE encoder (0..=127 => literal run of n+1, 129..=255 => repeat 257-n times).
pub(crate) fn packbits_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 8 + 16);
    let mut i = 0;
    let n = data.len();
    while i < n {
        // Check for a run of >= 3 identical bytes
        let mut run = 1usize;
        while i + run < n && run < 128 && data[i + run] == data[i] {
            run += 1;
        }
        if run >= 3 {
            out.push((257 - run) as u8);
            out.push(data[i]);
            i += run;
            continue;
        }
        // Accumulate literal run up to 128 bytes, stopping before any 3+ repeat run
        let lit_start = i;
        while i < n && (i - lit_start) < 128 {
            if i + 2 < n && data[i] == data[i + 1] && data[i] == data[i + 2] {
                break;
            }
            i += 1;
        }
        let lit_len = i - lit_start;
        out.push((lit_len - 1) as u8);
        out.extend_from_slice(&data[lit_start..i]);
    }
    out
}

/// Decodes a PackBits RLE stream into a raw byte buffer of exact length `expected_len`.
pub(crate) fn packbits_decode(rle: &[u8], expected_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(expected_len);
    let mut idx = 0usize;
    while idx < rle.len() && out.len() < expected_len {
        let hdr = rle[idx];
        idx += 1;
        if hdr <= 127 {
            let count = (hdr as usize + 1).min(expected_len - out.len());
            let end = (idx + count).min(rle.len());
            out.extend_from_slice(&rle[idx..end]);
            idx = end;
        } else if hdr >= 129 && idx < rle.len() {
            let val = rle[idx];
            idx += 1;
            let count = (257usize - hdr as usize).min(expected_len - out.len());
            out.resize(out.len() + count, val);
        }
    }
    if out.len() < expected_len {
        out.resize(expected_len, 0);
    }
    out
}

/// Decodes a PackBits RLE XOR stream directly onto `delta` inside `rect` (zero temp allocations).
fn apply_xor_rle(delta: &mut [i8], img_w: usize, rect: DirtyRect, rle: &[u8]) {
    let mut pos = 0usize; // linear index within rect (0..rect.w*rect.h)
    let total = rect.w * rect.h;
    let mut idx = 0usize;

    while idx < rle.len() && pos < total {
        let hdr = rle[idx];
        idx += 1;
        if hdr <= 127 {
            let count = (hdr as usize + 1).min(total - pos);
            for _ in 0..count {
                if idx >= rle.len() {
                    break;
                }
                let x_xor = rle[idx];
                idx += 1;
                if x_xor != 0 {
                    let rx = pos % rect.w;
                    let ry = pos / rect.w;
                    let dst_i = (rect.y + ry) * img_w + (rect.x + rx);
                    delta[dst_i] = ((delta[dst_i] as u8) ^ x_xor) as i8;
                }
                pos += 1;
            }
        } else if hdr >= 129 {
            if idx >= rle.len() {
                break;
            }
            let x_xor = rle[idx];
            idx += 1;
            let count = (257usize - hdr as usize).min(total - pos);
            if x_xor != 0 {
                for _ in 0..count {
                    let rx = pos % rect.w;
                    let ry = pos / rect.w;
                    let dst_i = (rect.y + ry) * img_w + (rect.x + rx);
                    delta[dst_i] = ((delta[dst_i] as u8) ^ x_xor) as i8;
                    pos += 1;
                }
            } else {
                // Fast-skip zero runs!
                pos += count;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_rle_undo_redo_and_clear_roundtrip_bit_exact() {
        let w = 64;
        let h = 48;
        let mut delta = vec![0i8; w * h];
        let mut hist = MaskHistory::default();

        // Step 1: Erase a 12x10 block
        let before1 = delta.clone();
        for y in 10..20 {
            for x in 15..27 {
                delta[y * w + x] = -127;
            }
        }
        assert!(hist.record_diff("Erase Brush", &before1, &delta, w, h));
        let snap1 = delta.clone();

        // No-op should not record
        assert!(!hist.record_diff("Noop", &snap1, &delta, w, h));
        assert_eq!(hist.state().undo_count, 1);

        // Step 2: Keep partial opacity diagonal
        let before2 = delta.clone();
        for i in 0..20 {
            delta[(5 + i) * w + (5 + i)] = 88;
        }
        assert!(hist.record_diff("Keep Wand", &before2, &delta, w, h));
        let snap2 = delta.clone();

        // Step 3: Clear All (undoable!)
        let before3 = delta.clone();
        delta.fill(0);
        assert!(hist.record_diff("Clear Edits", &before3, &delta, w, h));
        assert!(delta.iter().all(|&v| v == 0));

        // Undo Clear -> recovers snap2 bit-exact
        assert_eq!(hist.undo(&mut delta, w).as_deref(), Some("Clear Edits"));
        assert_eq!(delta, snap2);

        // Undo Keep Wand -> recovers snap1 bit-exact
        assert_eq!(hist.undo(&mut delta, w).as_deref(), Some("Keep Wand"));
        assert_eq!(delta, snap1);

        // Redo Keep Wand -> recovers snap2 bit-exact
        assert_eq!(hist.redo(&mut delta, w).as_deref(), Some("Keep Wand"));
        assert_eq!(delta, snap2);

        // New edit after undo discards Clear Edits from redo stack
        let before4 = delta.clone();
        delta[0] = -42;
        assert!(hist.record_diff("New Stroke", &before4, &delta, w, h));
        assert!(!hist.state().can_redo);
        assert_eq!(hist.state().undo_count, 3);
    }

    #[test]
    fn enforces_max_steps_eviction() {
        let w = 16;
        let h = 16;
        let mut delta = vec![0i8; w * h];
        let mut hist = MaskHistory::new(3, 1024 * 1024);
        for step in 1..=6i8 {
            let before = delta.clone();
            delta[step as usize] = step * 10;
            hist.record_diff(format!("Step {step}"), &before, &delta, w, h);
        }
        assert_eq!(hist.state().undo_count, 3);
        assert_eq!(hist.state().undo_label.as_deref(), Some("Step 6"));
    }
}
