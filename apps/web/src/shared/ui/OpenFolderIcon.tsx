import type { ReactNode } from "react";

interface OpenFolderIconProps {
  /** Opens the folder; undefined for a file, whose icon stays inert. */
  onOpen?: (() => void) | undefined;
  children: ReactNode;
}

/**
 * The icon in front of a name in a file list. A folder's icon opens it like
 * its name does (pointer cursor, click). The name link stays the keyboard
 * path, so the icon is not a second tab stop.
 */
export function OpenFolderIcon({ onOpen, children }: OpenFolderIconProps) {
  if (onOpen === undefined) {
    return <>{children}</>;
  }
  return (
    <span
      aria-hidden
      onClick={(event) => {
        event.stopPropagation();
        onOpen();
      }}
      style={{ display: "inline-flex", cursor: "pointer", flex: "none" }}
    >
      {children}
    </span>
  );
}
