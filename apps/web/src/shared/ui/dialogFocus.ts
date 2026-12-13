import type { InputRef } from "antd";
import { type RefObject, useCallback } from "react";

/**
 * Where a dialog puts the keyboard once it has opened. Ant Design focuses
 * the dialog itself and then its first button, the close (X) button, so
 * typing went nowhere and Enter closed the dialog. Pass the result as the
 * Modal's `afterOpenChange`.
 *
 * `selection` picks the text to select in an input: `"all"`, `"stem"` (the
 * name without its extension, for renaming a file) or nothing.
 */
export function useFocusOnOpen(
  ref: RefObject<InputRef | HTMLElement | null>,
  selection?: "all" | "stem",
): (open: boolean) => void {
  return useCallback(
    (open: boolean) => {
      const target = ref.current;
      if (!open || target === null) {
        return;
      }
      const input = target instanceof HTMLElement ? null : target.input;
      // Someone already typing here during the opening animation keeps what
      // they typed: selecting it now would let the next key replace it.
      if (document.activeElement === (input ?? target)) {
        return;
      }
      target.focus({ preventScroll: true });
      if (input === null || selection === undefined) {
        return;
      }
      const dot = input.value.lastIndexOf(".");
      const end = selection === "stem" && dot > 0 ? dot : input.value.length;
      input.setSelectionRange(0, end);
    },
    [ref, selection],
  );
}
