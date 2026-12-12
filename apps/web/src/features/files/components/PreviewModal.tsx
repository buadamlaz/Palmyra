import { useQuery } from "@tanstack/react-query";
import { Button, Empty, Modal, Skeleton, theme } from "antd";
import { IconDownload } from "@tabler/icons-react";
import { useRef } from "react";
import { useTranslation } from "react-i18next";
import { ErrorAlert } from "../../../shared/errors";
import type { FileItem } from "../types";
import { previewKind, previewUrl, startDownload } from "./fileKinds";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

function TextPreview({ file }: { file: FileItem }) {
  const { token } = theme.useToken();
  const text = useQuery({
    queryKey: ["files", "preview-text", file.id, file.updatedAt],
    queryFn: async ({ signal }) => {
      const response = await fetch(previewUrl(file.id), { credentials: "same-origin", signal });
      if (!response.ok) {
        throw new Error(String(response.status));
      }
      return response.text();
    },
    gcTime: 0,
  });
  if (text.isError) {
    return <ErrorAlert error={text.error} />;
  }
  if (text.data === undefined) {
    return <Skeleton active />;
  }
  return (
    <pre
      data-testid="preview-text"
      style={{
        margin: 0,
        maxHeight: "65vh",
        overflow: "auto",
        padding: token.padding,
        background: token.colorFillTertiary,
        borderRadius: token.borderRadius,
        fontSize: token.fontSizeSM,
        whiteSpace: "pre-wrap",
        wordBreak: "break-word",
      }}
    >
      {text.data}
    </pre>
  );
}

function PreviewBody({ file }: { file: FileItem }) {
  const { t } = useTranslation("files");
  const url = previewUrl(file.id);
  const media = { maxWidth: "100%", maxHeight: "70vh", display: "block", margin: "0 auto" };
  switch (previewKind(file.contentType)) {
    case "image":
      return <img src={url} alt={file.name} style={media} data-testid="preview-image" />;
    case "video":
      return (
        <video src={url} controls preload="metadata" style={media}>
          <track kind="captions" />
        </video>
      );
    case "audio":
      return (
        <audio src={url} controls preload="metadata" style={{ width: "100%" }}>
          <track kind="captions" />
        </audio>
      );
    case "pdf":
      return (
        <iframe
          src={url}
          title={file.name}
          sandbox=""
          style={{ width: "100%", height: "70vh", border: 0 }}
        />
      );
    case "text":
      return <TextPreview file={file} />;
    case null:
      return <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t("preview.unavailable")} />;
  }
}

/** Shows a file in the page when the browser can, with a download button. Mount it to open it. */
export function PreviewModal({ file, onClose }: { file: FileItem; onClose: () => void }) {
  const { t } = useTranslation("files");
  // Keyboard users land on Download, not on the close (X) button.
  const download = useRef<HTMLButtonElement>(null);
  return (
    <Modal
      open
      title={file.name}
      width={960}
      onCancel={onClose}
      afterOpenChange={(open) => {
        if (open) {
          download.current?.focus({ preventScroll: true });
        }
      }}
      destroyOnHidden
      footer={[
        <Button
          ref={download}
          key="download"
          icon={<IconDownload {...ICON} />}
          onClick={() => {
            startDownload(file.id);
          }}
        >
          {t("actions.download")}
        </Button>,
        <Button key="close" type="primary" onClick={onClose}>
          {t("actions.close")}
        </Button>,
      ]}
    >
      <PreviewBody file={file} />
    </Modal>
  );
}
