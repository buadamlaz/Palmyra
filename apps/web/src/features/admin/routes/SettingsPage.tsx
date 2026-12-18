import { Button, Flex, message, Skeleton, theme, Typography } from "antd";
import {
  IconArchive,
  IconDatabase,
  IconMail,
  IconPlus,
  IconRefresh,
  IconSearch,
  IconSettings,
  IconShield,
  IconUserCheck,
} from "@tabler/icons-react";
import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation } from "react-router";
import { ErrorAlert } from "../../../shared/errors";
import { useProviderPresets, useProviders, useSettings } from "../api/queries";
import { BackupPanel } from "../components/BackupPanel";
import { CoverSettings } from "../components/CoverSettings";
import { GeneralSettingsForm } from "../components/GeneralSettingsForm";
import { useBranding } from "../api/branding";
import { LogoSettings } from "../components/LogoSettings";
import { NetworkSettingsForm } from "../components/NetworkSettingsForm";
import { PasswordLoginPanel } from "../components/PasswordLoginPanel";
import { PresetRow } from "../components/PresetRow";
import { ProviderEditor, type ProviderEditorTarget } from "../components/ProviderEditor";
import { ProviderList } from "../components/ProviderList";
import { ProvidersGlobalToggle } from "../components/ProvidersGlobalToggle";
import { PublicLinkSettingsForm } from "../components/PublicLinkSettingsForm";
import { QuotaSettingsForm } from "../components/QuotaSettingsForm";
import { Section } from "../components/Section";
import { CaptchaSettingsForm } from "../components/CaptchaSettingsForm";
import { SecuritySettingsForm } from "../components/SecuritySettingsForm";
import { SeoSettingsForm } from "../components/SeoSettingsForm";
import { SettingsGroup } from "../components/SettingsGroup";
import { SettingsLoader } from "../components/SettingsLoader";
import { SmtpWorkspace } from "../components/SmtpWorkspace";
import { FormActions } from "../../../shared/ui/FormActions";

/** The groups in Palmr v3's order, with SEO after the general settings. */
export const SETTINGS_GROUPS = [
  "general",
  "seo",
  "email",
  "providers",
  "security",
  "storage",
  "backup",
] as const;

export type SettingsGroupKey = (typeof SETTINGS_GROUPS)[number];

const ICON = { "aria-hidden": true, focusable: "false", width: "1em", height: "1em" } as const;

function isGroup(value: string): value is SettingsGroupKey {
  return (SETTINGS_GROUPS as readonly string[]).includes(value);
}

/** `#security,storage` opens those groups; an address without one opens none, as in v3. */
function groupsInHash(hash: string): SettingsGroupKey[] {
  return hash.replace(/^#/, "").split(",").filter(isGroup);
}

function EmailGroup() {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const smtp = useSettings("smtp");
  if (smtp.isPending) {
    return <Skeleton active paragraph={{ rows: 8 }} />;
  }
  if (smtp.isError) {
    return (
      <Flex vertical gap={token.marginSM}>
        <ErrorAlert error={smtp.error} />
        <FormActions>
          <Button
            icon={<IconRefresh {...ICON} />}
            onClick={() => {
              void smtp.refetch();
            }}
          >
            {t("common.retry")}
          </Button>
        </FormActions>
      </Flex>
    );
  }
  return <SmtpWorkspace settings={smtp.data} />;
}

function ProvidersGroup() {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const providers = useProviders();
  const presets = useProviderPresets(true);
  const [editor, setEditor] = useState<ProviderEditorTarget | null>(null);
  const [created, setCreated] = useState<string | null>(null);
  const [toast, toastHolder] = message.useMessage();

  // Built-in providers that are not set up yet are listed too, off, as in v3.
  const configured = providers.data?.items ?? [];
  const available = (presets.data?.items ?? []).filter(
    (preset, index, all) =>
      preset.preset !== "generic" &&
      all.findIndex((other) => other.preset === preset.preset) === index &&
      !configured.some((provider) => provider.preset === preset.preset),
  );

  let list: ReactNode;
  if (providers.isPending) {
    list = <Skeleton active paragraph={{ rows: 4 }} />;
  } else if (providers.isError) {
    list = <ErrorAlert error={providers.error} />;
  } else if (configured.length === 0 && available.length === 0) {
    list = (
      <Flex
        vertical
        gap={token.marginXXS}
        data-testid="providers-empty"
        style={{
          padding: token.paddingLG,
          textAlign: "center",
          border: `${String(token.lineWidth)}px dashed ${token.colorBorder}`,
          borderRadius: token.borderRadiusLG,
        }}
      >
        <Typography.Text strong>{t("providers.empty.title")}</Typography.Text>
        <Typography.Text type="secondary">{t("providers.empty.description")}</Typography.Text>
      </Flex>
    );
  } else {
    list = (
      <Flex vertical gap={0}>
        {configured.length === 0 ? null : (
          <ProviderList
            providers={configured}
            created={created}
            onEdit={(provider) => {
              setEditor({ mode: "edit", provider });
            }}
          />
        )}
        {available.length === 0 ? null : (
          <ul
            aria-label={t("providers.list.available")}
            data-testid="provider-preset-list"
            style={{ margin: 0, padding: 0 }}
          >
            {available.map((preset) => (
              <PresetRow
                key={preset.preset}
                preset={preset}
                onConfigure={(chosen, enable) => {
                  setEditor({ mode: "create", preset: chosen, enable });
                }}
              />
            ))}
          </ul>
        )}
      </Flex>
    );
  }

  return (
    <>
      <Section
        title={t("providers.list.title")}
        testId="providers-section"
        extra={
          editor === null ? (
            <Button
              icon={<IconPlus {...ICON} />}
              onClick={() => {
                setEditor({ mode: "create" });
              }}
            >
              {t("providers.addCustom")}
            </Button>
          ) : undefined
        }
      >
        {editor === null ? (
          <Flex vertical gap={token.margin}>
            <ProvidersGlobalToggle />
            {list}
          </Flex>
        ) : (
          <ProviderEditor
            target={editor}
            onClose={() => {
              setEditor(null);
            }}
            onCreated={(id, name) => {
              setCreated(id);
              void toast.success(t("providers.form.createdNotice", { name }));
            }}
          />
        )}
      </Section>
      {toastHolder}
      <PasswordLoginPanel />
    </>
  );
}

export interface AdminSettingsPageProps {
  locales: readonly string[];
}

/**
 * The General and SEO groups show a branding picture beside their forms. Its
 * state comes from the full settings read, which also carries the forms'
 * values; waiting for it keeps a group to that one request.
 */
function BrandingGroupBody({ children }: { children: ReactNode }) {
  const branding = useBranding();
  return branding.isPending ? <Skeleton active paragraph={{ rows: 4 }} /> : children;
}

/**
 * Palmr v3's settings page: one card per group, each opened from its
 * header and saved section by section.
 */
export function AdminSettingsPage({ locales }: AdminSettingsPageProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const { hash } = useLocation();
  const [open, setOpen] = useState<ReadonlySet<SettingsGroupKey>>(
    () => new Set(groupsInHash(hash)),
  );

  // A new address hash opens its groups as well, keeping the ones already open.
  const [seenHash, setSeenHash] = useState(hash);
  if (hash !== seenHash) {
    setSeenHash(hash);
    const requested = groupsInHash(hash);
    if (requested.length > 0) {
      setOpen((current) => new Set([...current, ...requested]));
    }
  }

  useEffect(() => {
    const first = groupsInHash(hash)[0];
    const target = first === undefined ? null : document.getElementById(first);
    if (target !== null && "scrollIntoView" in target) {
      target.scrollIntoView({ block: "start" });
    }
  }, [hash]);

  const toggle = (group: SettingsGroupKey) => {
    setOpen((current) => {
      const next = new Set(current);
      if (next.has(group)) {
        next.delete(group);
      } else {
        next.add(group);
      }
      return next;
    });
  };

  const groups: Record<
    SettingsGroupKey,
    { icon: ReactNode; title: string; description: string; body: () => ReactNode }
  > = {
    general: {
      icon: <IconSettings {...ICON} />,
      title: t("settings.general.title"),
      description: t("settings.general.description"),
      body: () => (
        <BrandingGroupBody>
          <>
            <SettingsLoader
              group="general"
              title={t("settings.general.title")}
              description={t("settings.general.description")}
              testId="settings-general"
            >
              {(settings) => <GeneralSettingsForm settings={settings} locales={locales} />}
            </SettingsLoader>
            <LogoSettings />
            <SettingsLoader
              group="network"
              title={t("settings.network.title")}
              description={t("settings.network.description")}
              testId="settings-network"
            >
              {(settings) => <NetworkSettingsForm settings={settings} />}
            </SettingsLoader>
          </>
        </BrandingGroupBody>
      ),
    },
    seo: {
      icon: <IconSearch {...ICON} />,
      title: t("settings.seo.title"),
      description: t("settings.seo.description"),
      body: () => (
        <BrandingGroupBody>
          <>
            <SettingsLoader
              group="seo"
              title={t("settings.seo.title")}
              description={t("settings.seo.description")}
              testId="settings-seo"
            >
              {(settings) => <SeoSettingsForm settings={settings} />}
            </SettingsLoader>
            <CoverSettings />
          </>
        </BrandingGroupBody>
      ),
    },
    email: {
      icon: <IconMail {...ICON} />,
      title: t("smtp.pageTitle"),
      description: t("smtp.pageDescription"),
      body: () => <EmailGroup />,
    },
    providers: {
      icon: <IconUserCheck {...ICON} />,
      title: t("providers.title"),
      description: t("providers.description"),
      body: () => <ProvidersGroup />,
    },
    security: {
      icon: <IconShield {...ICON} />,
      title: t("sections.security"),
      description: t("settings.description"),
      body: () => (
        <>
          <SettingsLoader
            group="security"
            title={t("settings.security.title")}
            description={t("settings.security.description")}
            testId="settings-security"
          >
            {(settings) => <SecuritySettingsForm settings={settings} />}
          </SettingsLoader>
          <SettingsLoader
            group="captcha"
            title={t("settings.captcha.title")}
            description={t("settings.captcha.description")}
            testId="settings-captcha"
          >
            {(settings) => <CaptchaSettingsForm settings={settings} />}
          </SettingsLoader>
          <SettingsLoader
            group="public-links"
            title={t("settings.publicLinks.title")}
            description={t("settings.publicLinks.description")}
            testId="settings-public-links"
          >
            {(settings) => <PublicLinkSettingsForm settings={settings} />}
          </SettingsLoader>
        </>
      ),
    },
    storage: {
      icon: <IconDatabase {...ICON} />,
      title: t("settings.quotas.title"),
      description: t("settings.quotas.description"),
      body: () => (
        <SettingsLoader
          group="quotas"
          title={t("settings.quotas.title")}
          description={t("settings.quotas.description")}
          testId="settings-quotas"
        >
          {(settings) => <QuotaSettingsForm settings={settings} />}
        </SettingsLoader>
      ),
    },
    backup: {
      icon: <IconArchive {...ICON} />,
      title: t("backup.title"),
      description: t("backup.description"),
      body: () => <BackupPanel />,
    },
  };

  return (
    <Flex vertical gap={token.marginLG} data-testid="admin-settings-page">
      {SETTINGS_GROUPS.map((key) => {
        const group = groups[key];
        return (
          <SettingsGroup
            key={key}
            id={key}
            icon={group.icon}
            title={group.title}
            description={group.description}
            open={open.has(key)}
            onToggle={() => {
              toggle(key);
            }}
          >
            {open.has(key) ? group.body() : null}
          </SettingsGroup>
        );
      })}
    </Flex>
  );
}
