import { useEffect } from "react";
import { brandingAssetUrl, useBrandingRevision } from "../../shared/api/brandingRevision";
import { useBootState } from "./bootState";

export const FAVICON_LINK_ATTRIBUTE = "data-palmyra-favicon";

/**
 * Keeps the document's `<link rel="icon">` (the one the server's shell
 * renders, or one added here) on the instance favicon, so a logo an admin
 * uploads or resets shows in the browser tab without a reload. A disabled
 * favicon removes the link.
 */
export function DocumentFavicon() {
  const { bootstrap } = useBootState();
  const revision = useBrandingRevision();
  const href =
    bootstrap.faviconUrl === null ? null : brandingAssetUrl(bootstrap.faviconUrl, revision);

  useEffect(() => {
    // The server's shell already carries one; it is reused, never duplicated.
    const [existing, ...extra] =
      document.head.querySelectorAll<HTMLLinkElement>('link[rel~="icon"]');
    for (const link of extra) {
      link.remove();
    }
    if (href === null) {
      existing?.remove();
      return;
    }
    const link = existing ?? document.createElement("link");
    link.rel = "icon";
    link.setAttribute(FAVICON_LINK_ATTRIBUTE, "");
    if (link.getAttribute("href") !== href) {
      link.href = href;
    }
    if (existing === undefined) {
      document.head.append(link);
    }
  }, [href]);

  return null;
}
