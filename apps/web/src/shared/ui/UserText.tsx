import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

/**
 * Text someone typed (a file, folder, share or user name, an address, a
 * description) shown on its own. It is isolated from the surrounding text and
 * takes its direction from its own first strong letter, so in Arabic, Persian
 * or Hebrew "photo (1)" does not turn into "(photo (1" and an Arabic name in an
 * English page stays readable. Values placed inside a translated sentence are
 * isolated by i18n already (see `isolateValue`).
 */
export function UserText({ children }: { children: ReactNode }) {
  return <bdi>{children}</bdi>;
}

const FIRST_STRONG_ISOLATE = "\u2068";
const POP_DIRECTIONAL_ISOLATE = "\u2069";

/**
 * Joins folder names into a "Files / Projects / 2026" line. In a right-to-left
 * language each name is isolated so the separators stay between them.
 */
export function useJoinedPath(): (names: readonly string[]) => string {
  const { i18n } = useTranslation();
  const rtl = i18n.dir() === "rtl";
  return (names) =>
    names
      .map((name) => (rtl ? `${FIRST_STRONG_ISOLATE}${name}${POP_DIRECTIONAL_ISOLATE}` : name))
      .join(" / ");
}
