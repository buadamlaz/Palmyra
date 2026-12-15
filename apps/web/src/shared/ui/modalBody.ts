import type { CSSProperties } from "react";

/** The width of the focus ring around a focused field: antd `controlOutlineWidth`. */
export const FOCUS_RING_WIDTH = 2;

/**
 * The body of a dialog that scrolls on its own, so its footer stays in view;
 * `offset` is the height kept for the title and footer. A scrolling box clips
 * whatever is drawn outside it on every side, and a full-width field draws its
 * focus ring just outside its border. The body keeps a ring-wide gutter inside
 * and gives it back outside, so the ring shows whole and nothing moves.
 */
export function scrollingModalBody(offset: number): CSSProperties {
  return {
    maxHeight: `calc(100vh - ${String(offset)}px)`,
    overflowY: "auto",
    padding: FOCUS_RING_WIDTH,
    margin: -FOCUS_RING_WIDTH,
  };
}
