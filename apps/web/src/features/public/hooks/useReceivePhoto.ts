import { useEffect, useState } from "react";
import defaultPhoto from "../receive-backdrop.webp";

/** Today's picture, fetched from Bing by this instance and served by it. */
const TODAY = "/api/v1/public/backdrop/image";
/** The photo is being chosen: the frame shows its dark backdrop without a picture. */
const PHOTO_PENDING = "";
/** How long today's picture may take to load before the default photo is shown instead. */
const LOAD_BUDGET_MS = 4000;

/**
 * The photo of the full-background layout: today's picture once it has
 * loaded; the bundled default photo when there is none (the server answers
 * 404), it fails to load or it takes too long. `null` without that layout.
 */
export function useReceivePhoto(enabled: boolean): string | null {
  const [loaded, setLoaded] = useState<boolean | null>(null);

  useEffect(() => {
    if (!enabled) return;
    let settled = false;
    const settle = (ok: boolean) => {
      if (settled) return;
      settled = true;
      setLoaded(ok);
    };
    const image = new Image();
    image.onload = () => {
      settle(true);
    };
    image.onerror = () => {
      settle(false);
    };
    image.src = TODAY;
    const timer = window.setTimeout(() => {
      settle(false);
    }, LOAD_BUDGET_MS);
    return () => {
      settled = true;
      window.clearTimeout(timer);
      image.onload = null;
      image.onerror = null;
    };
  }, [enabled]);

  if (!enabled) return null;
  if (loaded === null) return PHOTO_PENDING;
  return loaded ? TODAY : defaultPhoto;
}
