import { UploadDock } from "./UploadDock";
import { UploadModal } from "./UploadModal";

/** The upload dialog and its minimised panel, mounted once by the app shell. */
export function UploadCenter() {
  return (
    <>
      <UploadModal />
      <UploadDock />
    </>
  );
}
