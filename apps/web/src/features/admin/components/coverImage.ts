/** The canvas every chat app shows uncropped, and the only one the server takes. */
export const COVER_WIDTH = 1200;
export const COVER_HEIGHT = 630;
const COVER_MAX_BYTES = 1024 * 1024;
/** Tried in order until the picture is within the server's size limit. */
const QUALITIES = [0.9, 0.8, 0.6, 0.4] as const;

/** The centred part of a picture that fills the cover without distortion. */
export function coverCrop(width: number, height: number) {
  const scale = Math.max(COVER_WIDTH / width, COVER_HEIGHT / height);
  const cropWidth = COVER_WIDTH / scale;
  const cropHeight = COVER_HEIGHT / scale;
  return {
    x: (width - cropWidth) / 2,
    y: (height - cropHeight) / 2,
    width: cropWidth,
    height: cropHeight,
  };
}

/** Any picture this browser can open as a cover JPEG; `null` when it cannot. */
export async function renderCover(file: Blob): Promise<Blob | null> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    return null;
  }
  const canvas = document.createElement("canvas");
  canvas.width = COVER_WIDTH;
  canvas.height = COVER_HEIGHT;
  const context = canvas.getContext("2d");
  if (context === null) {
    bitmap.close();
    return null;
  }
  // JPEG has no transparency: what is see-through becomes white, not black.
  context.fillStyle = "white";
  context.fillRect(0, 0, COVER_WIDTH, COVER_HEIGHT);
  context.imageSmoothingQuality = "high";
  const crop = coverCrop(bitmap.width, bitmap.height);
  context.drawImage(
    bitmap,
    crop.x,
    crop.y,
    crop.width,
    crop.height,
    0,
    0,
    COVER_WIDTH,
    COVER_HEIGHT,
  );
  bitmap.close();
  for (const quality of QUALITIES) {
    const cover = await new Promise<Blob | null>((resolve) => {
      canvas.toBlob(resolve, "image/jpeg", quality);
    });
    if (cover !== null && cover.size <= COVER_MAX_BYTES) {
      return cover;
    }
  }
  return null;
}
