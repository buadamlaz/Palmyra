import type { GlobalToken } from "antd";
import { createContext, type CSSProperties, useContext, useEffect } from "react";

/**
 * The frame of the public pages (home, share and receive links) can show a
 * full-page photo behind everything. A page asks for one while it is shown;
 * the frame then dims the photo and turns its bars to frosted glass, so any
 * picture stays readable. An empty URL keeps the photo layout with only the
 * dark backdrop, while the picture is still being chosen.
 */
export interface PublicFrame {
  photo: string | null;
  setPhoto: (url: string | null) => void;
}

export const PublicFrameContext = createContext<PublicFrame>({
  photo: null,
  setPhoto: () => undefined,
});

/** Shows `url` behind the public frame while the calling page is mounted. */
export function usePublicPhoto(url: string | null): void {
  const { setPhoto } = useContext(PublicFrameContext);
  useEffect(() => {
    setPhoto(url);
    return () => {
      setPhoto(null);
    };
  }, [setPhoto, url]);
}

/** Whether the public frame currently shows a photo. */
export function useOnPublicPhoto(): boolean {
  return useContext(PublicFrameContext).photo !== null;
}

/** Frosted glass over the photo: the surface colour, partly see-through, blurred behind. */
export function glassSurface(token: GlobalToken, opacity = 72): CSSProperties {
  return {
    background: `color-mix(in srgb, ${token.colorBgContainer} ${String(opacity)}%, transparent)`,
    backdropFilter: "blur(16px) saturate(140%)",
    WebkitBackdropFilter: "blur(16px) saturate(140%)",
    border: `${String(token.lineWidth)}px ${token.lineType} rgba(255, 255, 255, 0.12)`,
  };
}
