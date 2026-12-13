import { IconDownload, IconFolderSymlink, IconShare, IconTrash, IconX } from "@tabler/icons-react";
import { Button, Flex, Grid, theme, Tooltip, Typography } from "antd";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { formatBytes } from "../../../shared/format/bytes";

const ICON = { "aria-hidden": true, focusable: "false", width: 16, height: 16 } as const;

interface SelectionBarProps {
  count: number;
  totalBytes: number;
  /** Absent hides the action. A selection always downloads: one file as itself, else one ZIP. */
  onShare?: (() => void) | undefined;
  onDownload?: (() => void) | undefined;
  onMove: () => void;
  onDelete: () => void;
  onClear: () => void;
}

interface BarAction {
  key: string;
  label: string;
  icon: ReactNode;
  danger?: boolean;
  onClick: () => void;
}

/**
 * The bulk bar of the design: what is selected (and how much) with "clear" at
 * the start, the actions for the selection grouped at the end. On a phone the
 * actions become icon buttons, each still named for screen readers.
 */
export function SelectionBar({
  count,
  totalBytes,
  onShare,
  onDownload,
  onMove,
  onDelete,
  onClear,
}: SelectionBarProps) {
  const { t, i18n } = useTranslation("files");
  const { token } = theme.useToken();
  const screens = Grid.useBreakpoint();
  const compact = screens.sm !== true;

  const actions: BarAction[] = [
    ...(onShare === undefined
      ? []
      : [
          {
            key: "share",
            label: t("actions.share"),
            icon: <IconShare {...ICON} />,
            onClick: onShare,
          },
        ]),
    ...(onDownload === undefined
      ? []
      : [
          {
            key: "download",
            label: t("actions.download"),
            icon: <IconDownload {...ICON} />,
            onClick: onDownload,
          },
        ]),
    {
      key: "move",
      label: t("actions.move"),
      icon: <IconFolderSymlink {...ICON} />,
      onClick: onMove,
    },
    {
      key: "delete",
      label: t("actions.delete"),
      icon: <IconTrash {...ICON} />,
      danger: true,
      onClick: onDelete,
    },
  ];

  return (
    <Flex
      align="center"
      gap={token.marginXS}
      wrap
      role="toolbar"
      aria-label={t("selection.label")}
      data-testid="files-selection"
      style={{
        paddingBlock: token.paddingXS,
        paddingInline: token.paddingSM,
        background: token.colorPrimaryBg,
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorPrimaryBorder}`,
        borderRadius: token.borderRadiusLG,
      }}
    >
      <Flex align="center" gap={token.marginXS} style={{ flex: "1 1 auto", minWidth: 0 }}>
        {compact ? (
          <Tooltip title={t("selection.clear")}>
            <Button
              size="small"
              type="text"
              icon={<IconX {...ICON} />}
              aria-label={t("selection.clear")}
              onClick={onClear}
            />
          </Tooltip>
        ) : null}
        <Typography.Text strong style={{ fontSize: token.fontSizeSM, whiteSpace: "nowrap" }}>
          {t("selection.count", { count })}
        </Typography.Text>
        {compact ? null : (
          <>
            <Typography.Text
              type="secondary"
              style={{ fontSize: token.fontSizeSM, whiteSpace: "nowrap" }}
              data-testid="files-selection-size"
            >
              {formatBytes(totalBytes, i18n.language)}
            </Typography.Text>
            <Button size="small" type="link" onClick={onClear}>
              {t("selection.clear")}
            </Button>
          </>
        )}
      </Flex>
      <Flex align="center" gap={token.marginXS} wrap style={{ marginInlineStart: "auto" }}>
        {actions.map((action) =>
          compact ? (
            <Tooltip key={action.key} title={action.label}>
              <Button
                size="small"
                icon={action.icon}
                aria-label={action.label}
                danger={action.danger === true}
                onClick={action.onClick}
              />
            </Tooltip>
          ) : (
            <Button
              key={action.key}
              size="small"
              icon={action.icon}
              danger={action.danger === true}
              onClick={action.onClick}
            >
              {action.label}
            </Button>
          ),
        )}
      </Flex>
    </Flex>
  );
}
