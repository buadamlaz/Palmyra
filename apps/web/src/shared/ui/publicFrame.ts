import { createContext, useContext, useEffect } from "react";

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
