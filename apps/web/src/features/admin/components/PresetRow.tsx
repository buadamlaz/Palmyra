import { IconEdit } from "@tabler/icons-react";
import { Button, Flex, Switch, theme, Tooltip, Typography } from "antd";
import { useTranslation } from "react-i18next";
import type { ProviderPreset } from "../types";
import { PresetIcon } from "./ProviderRow";

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

interface PresetRowProps {
  preset: ProviderPreset;
  onConfigure: (preset: ProviderPreset, enable: boolean) => void;
}

/**
 * A built-in provider that has not been set up yet. It is listed off, as in
 * Palmr v3; the switch or the pencil opens the form with the preset filled in.
 * Nothing to test, move or delete yet, so the row ends at the pencil (as v3's
 * official rows did), with no empty slot for a menu.
 */
export function PresetRow({ preset, onConfigure }: PresetRowProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const name = preset.displayName;
  return (
    <li
      data-testid="provider-preset-row"
      data-preset={preset.preset}
      style={{
        listStyle: "none",
        padding: `${String(token.paddingSM)}px ${String(token.padding)}px`,
        marginBottom: token.marginXS,
        border: `${String(token.lineWidth)}px ${token.lineType} ${token.colorBorderSecondary}`,
        borderRadius: token.borderRadiusLG,
        background: token.colorBgContainer,
      }}
    >
      <Flex align="center" gap={token.marginSM}>
        <span aria-hidden="true" style={{ width: 18, flex: "none" }} />
        <span style={{ fontSize: 22, lineHeight: 1, display: "inline-flex", flex: "none" }}>
          <PresetIcon preset={preset.preset} />
        </span>
        <Flex vertical gap={2} style={{ flex: 1, minWidth: 0 }}>
          <Flex align="center" gap={token.marginXS} style={{ minWidth: 0 }}>
            <span
              style={{
                width: 8,
                height: 8,
                borderRadius: "50%",
                flex: "none",
                background: token.colorTextQuaternary,
              }}
            />
            <Typography.Text strong ellipsis>
              {name}
            </Typography.Text>
          </Flex>
          <Typography.Text type="secondary" style={{ fontSize: token.fontSizeSM }}>
            <span>{t(`providers.row.protocol.${preset.protocol}`)}</span>
            {" · "}
            <span>{preset.preset}</span>
            {" · "}
            <span>{t("providers.row.notConfigured")}</span>
          </Typography.Text>
        </Flex>
        <Switch
          checked={false}
          aria-label={t("providers.row.toggle", { name })}
          onChange={() => {
            onConfigure(preset, true);
          }}
        />
        <Tooltip title={t("providers.row.edit")}>
          <Button
            type="text"
            aria-label={t("providers.row.editLabel", { name })}
            icon={<IconEdit {...ICON} />}
            onClick={() => {
              onConfigure(preset, false);
            }}
          />
        </Tooltip>
      </Flex>
    </li>
  );
}
