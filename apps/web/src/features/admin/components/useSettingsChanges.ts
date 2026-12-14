import { type Control, type FieldValues, useWatch } from "react-hook-form";
import type { z } from "zod";

/**
 * Whether a settings form has something to save, decided by the same patch
 * the Save button would send. A value typed back to what is saved, a list in
 * another order or whitespace the server trims is no change: Save stays off
 * and nothing reads "unsaved". Values the schema refuses count as a change,
 * so Save stays on and pressing it shows why.
 */
export function useSettingsChanges<Values extends FieldValues>(
  control: Control<Values>,
  isDirty: boolean,
  schema: z.ZodType,
  patchOf: (values: Values) => object,
): boolean {
  const values = useWatch({ control }) as Values;
  if (!isDirty) {
    return false;
  }
  if (!schema.safeParse(values).success) {
    return true;
  }
  return Object.keys(patchOf(values)).length > 0;
}
