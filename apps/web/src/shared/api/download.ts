/**
 * Starts a download through a temporary anchor: the server answers with an
 * attachment, so the browser streams it to disk however large it is and the
 * page stays where it is.
 */
export function startDownload(url: string): void {
  const link = document.createElement("a");
  link.href = url;
  link.rel = "noopener";
  document.body.append(link);
  link.click();
  link.remove();
}
