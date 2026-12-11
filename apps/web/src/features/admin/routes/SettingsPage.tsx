import { Button, Flex, Skeleton, theme, Typography } from "antd";
import {
  IconDatabase,
  IconMail,
  IconSettings,
  IconShield,
  IconUserCheck,
} from "@tabler/icons-react";
import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation } from "react-router";
import { ErrorAlert } from "../../../shared/errors";
import { useProviders, useSettings } from "../api/queries";
import { GeneralSettingsForm } from "../components/GeneralSettingsForm";
import { PasswordLoginPanel } from "../components/PasswordLoginPanel";
import { ProviderEditor, type ProviderEditorTarget } from "../components/ProviderEditor";
import { ProviderList } from "../components/ProviderList";
import { ProvidersGlobalToggle } from "../components/ProvidersGlobalToggle";
import { PublicLinkSettingsForm } from "../components/PublicLinkSettingsForm";
import { QuotaSettingsForm } from "../components/QuotaSettingsForm";
import { Section } from "../components/Section";
import { SecuritySettingsForm } from "../components/SecuritySettingsForm";
import { SettingsGroup } from "../components/SettingsGroup";
import { SettingsLoader } from "../components/SettingsLoader";
import { SmtpWorkspace } from "../components/SmtpWorkspace";

/** The groups in Palmr v3's order. */
export const SETTINGS_GROUPS = ["general", "email", "providers", "security", "storage"] as const;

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
      <Flex vertical gap={token.marginSM} align="flex-start">
        <ErrorAlert error={smtp.error} />
        <Button
          onClick={() => {
            void smtp.refetch();
          }}
        >
          {t("common.retry")}
        </Button>
      </Flex>
    );
  }
  return <SmtpWorkspace settings={smtp.data} />;
}

function ProvidersGroup() {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const providers = useProviders();
  const [editor, setEditor] = useState<ProviderEditorTarget | null>(null);

  let list: ReactNode;
  if (providers.isPending) {
    list = <Skeleton active paragraph={{ rows: 4 }} />;
  } else if (providers.isError) {
    list = <ErrorAlert error={providers.error} />;
  } else if (providers.data.items.length === 0) {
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
      <ProviderList
        providers={providers.data.items}
        onEdit={(provider) => {
          setEditor({ mode: "edit", provider });
        }}
      />
    );
  }

  return (
    <>
      <Section
        title={t("providers.list.title")}
        testId="providers-section"
        extra={
          <Button
            type="primary"
            onClick={() => {
              setEditor({ mode: "create" });
            }}
          >
            {t("providers.add")}
          </Button>
        }
      >
        <Flex vertical gap={token.margin}>
          <ProvidersGlobalToggle />
          {list}
        </Flex>
      </Section>
      <PasswordLoginPanel />
      <ProviderEditor
        target={editor}
        onClose={() => {
          setEditor(null);
        }}
      />
    </>
  );
}

export interface AdminSettingsPageProps {
  locales: readonly string[];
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
        <SettingsLoader
          group="general"
          title={t("settings.general.title")}
          description={t("settings.general.description")}
          testId="settings-general"
        >
          {(settings) => <GeneralSettingsForm settings={settings} locales={locales} />}
        </SettingsLoader>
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
