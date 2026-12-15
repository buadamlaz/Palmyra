import type { CSSProperties } from "react";

/** The width of the focus ring around a focused field: antd `controlOutlineWidth`. */
export const FOCUS_RING_WIDTH = 2;

/**
 * A box that scrolls on its own once its content passes `maxHeight`. A
 * scrolling box clips whatever is drawn outside it on every side: a full-width
 * field's focus ring, and the sub-pixel overhang of rows such as progress bars,
 * which otherwise shows a scrollbar with nothing to scroll. The box keeps a
 * ring-wide gutter inside and gives it back outside, so both stay inside it
 * and nothing moves.
 */
export function scrollingBox(maxHeight: number | string): CSSProperties {
  return {
    maxHeight,
    overflowY: "auto",
    padding: FOCUS_RING_WIDTH,
    margin: -FOCUS_RING_WIDTH,
  };
}

/**
 * The body of a dialog that scrolls on its own, so its footer stays in view;
 * `offset` is the height kept for the title and footer.
 */
export function scrollingModalBody(offset: number): CSSProperties {
  return scrollingBox(`calc(100vh - ${String(offset)}px)`);
}
