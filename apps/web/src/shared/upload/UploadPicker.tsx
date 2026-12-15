import { IconCloudUpload, IconFileUpload, IconFolderUp } from "@tabler/icons-react";
import { Button, Flex, theme, Typography } from "antd";
import { type DragEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { fromDataTransfer, fromFileList, type PickedFile } from "./pick";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

export interface UploadPickerProps {
  /** Called with everything picked or dropped, folders walked through. */
  onPick: (files: PickedFile[]) => void;
  /** Extensions the file dialog offers, e.g. `.pdf,.indd`; the folder dialog takes everything. */
  accept?: string;
  /** A line under the title: limits or where the files go. */
  hint?: ReactNode;
  disabled?: boolean;
  testId?: string;
}

function carriesFiles(event: DragEvent): boolean {
  return event.dataTransfer.types.includes("Files");
}

/**
 * The one way to choose files for an upload, everywhere: a compact drop area
 * with "Add files" and "Add folder". A folder keeps its tree, so a package
 * arrives with its links where the document expects them.
 */
export function UploadPicker({
  onPick,
  accept,
  hint,
  disabled = false,
  testId,
}: UploadPickerProps) {
  const { t } = useTranslation("common");
  const { token } = theme.useToken();
  const filesInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  const [dragging, setDragging] = useState(false);

  // React has no prop for the folder picker attribute.
  useEffect(() => {
    folderInput.current?.setAttribute("webkitdirectory", "");
  }, []);

  const take = (input: HTMLInputElement | null) => {
    if (input?.files !== null && input?.files !== undefined && input.files.length > 0) {
      onPick(fromFileList(input.files));
    }
    if (input !== null) {
      // The same file or folder can be picked again.
      input.value = "";
    }
  };

  return (
    <div
      data-testid={testId ?? "upload-picker"}
      data-dragging={dragging}
      onDragOver={(event) => {
        if (!disabled && carriesFiles(event)) {
          event.preventDefault();
          event.dataTransfer.dropEffect = "copy";
          setDragging(true);
        }
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
          setDragging(false);
        }
      }}
      onDrop={(event) => {
        if (disabled || !carriesFiles(event)) {
          return;
        }
        event.preventDefault();
        setDragging(false);
        void fromDataTransfer(event.dataTransfer).then((picked) => {
          if (picked.length > 0) {
            onPick(picked);
          }
        });
      }}
      style={{
        borderRadius: token.borderRadiusLG,
        border: `${String(token.lineWidth)}px dashed ${dragging ? token.colorPrimary : token.colorBorder}`,
        background: dragging ? token.colorPrimaryBg : token.colorFillQuaternary,
        padding: `${String(token.paddingSM)}px ${String(token.padding)}px`,
        transition: `border-color ${token.motionDurationMid}, background ${token.motionDurationMid}`,
      }}
    >
      <Flex align="center" justify="space-between" gap={token.marginSM} wrap>
        <Flex align="center" gap={token.marginSM} style={{ minWidth: 0, flex: "1 1 200px" }}>
          <span
            aria-hidden="true"
            style={{
              display: "inline-grid",
              placeItems: "center",
              flex: "none",
              width: 36,
              height: 36,
              borderRadius: "50%",
              background: token.colorPrimaryBg,
              color: token.colorPrimary,
            }}
          >
            <IconCloudUpload width={20} height={20} />
          </span>
          <Flex vertical style={{ minWidth: 0 }}>
            <Typography.Text strong>
              {dragging ? t("picker.dropHere") : t("picker.drop")}
            </Typography.Text>
            {hint === undefined ? null : (
              <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
                {hint}
              </Typography.Text>
            )}
          </Flex>
        </Flex>
        <Flex gap={token.marginXS} wrap>
          <Button
            icon={<IconFileUpload {...ICON} />}
            disabled={disabled}
            onClick={() => {
              filesInput.current?.click();
            }}
          >
            {t("picker.addFiles")}
          </Button>
          <Button
            icon={<IconFolderUp {...ICON} />}
            disabled={disabled}
            onClick={() => {
              folderInput.current?.click();
            }}
          >
            {t("picker.addFolder")}
          </Button>
        </Flex>
      </Flex>
      <input
        ref={filesInput}
        type="file"
        multiple
        hidden
        data-testid="upload-picker-files"
        {...(accept === undefined ? {} : { accept })}
        onChange={(event) => {
          take(event.currentTarget);
        }}
      />
      <input
        ref={folderInput}
        type="file"
        multiple
        hidden
        data-testid="upload-picker-folder"
        onChange={(event) => {
          take(event.currentTarget);
        }}
      />
    </div>
  );
}
