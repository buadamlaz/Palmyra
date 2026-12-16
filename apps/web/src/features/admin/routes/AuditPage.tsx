import { Button, Card, Flex, Skeleton, theme } from "antd";
import { type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation, useSearchParams } from "react-router";
import { ApiError, ErrorAlert } from "../../../shared/errors";
import { type AuditListParams, auditSearch, parseAuditParams, trailOf } from "../api/params";
import { useAuditEvents } from "../api/queries";
import { AuditDetailModal } from "../components/AuditDetailModal";
import { AuditTable } from "../components/AuditTable";
import { AuditToolbar } from "../components/AuditToolbar";
import { CursorPager } from "../components/CursorPager";
import type { AuditEvent } from "../types";

interface AuditPageProps {
  /** The page header (the v3 header lives in the app shell). */
  header: ReactNode;
}

/** The audit log: who did what, when and from where, newest first. */
export function AuditPage({ header }: AuditPageProps) {
  const { t } = useTranslation("admin");
  const { token } = theme.useToken();
  const [search, setSearch] = useSearchParams();
  const location = useLocation();
  const params = useMemo(() => parseAuditParams(search), [search]);
  const trail = trailOf(location.state);
  const events = useAuditEvents(params);
  const [opened, setOpened] = useState<AuditEvent | null>(null);

  const go = (next: AuditListParams, nextTrail: readonly (string | null)[], replace = false) => {
    setSearch(auditSearch(next), { replace, state: { trail: nextTrail } });
  };
  const restart = (change: Partial<AuditListParams>, replace = false) => {
    go({ ...params, ...change, cursor: null }, [], replace);
  };

  const filtered =
    params.q !== "" ||
    params.group !== null ||
    params.result !== null ||
    params.from !== null ||
    params.to !== null;
  const nextCursor = events.data?.nextCursor ?? null;
  const items = events.data?.items ?? [];
  const cursorInvalid = events.error instanceof ApiError && events.error.code === "CURSOR_INVALID";

  return (
    <section data-testid="admin-audit-page">
      <div style={{ marginBottom: token.marginLG }}>{header}</div>
      <Card variant="outlined" styles={{ body: { padding: token.paddingMD } }}>
        <Flex vertical gap={token.margin}>
          <AuditToolbar
            params={params}
            onSearch={(q) => {
              restart({ q }, true);
            }}
            onChange={(change) => {
              restart(change);
            }}
          />
          {events.isError && events.data === undefined ? (
            <Flex vertical gap={token.marginXS} align="flex-start">
              <ErrorAlert error={events.error} />
              {cursorInvalid ? (
                <Button
                  onClick={() => {
                    restart({});
                  }}
                >
                  {t("pager.first")}
                </Button>
              ) : null}
            </Flex>
          ) : events.isPending ? (
            <Skeleton active paragraph={{ rows: 6 }} />
          ) : (
            <AuditTable
              events={items}
              loading={events.isFetching && events.isPlaceholderData}
              filtered={filtered}
              onClearFilters={() => {
                restart({ q: "", group: null, result: null, from: null, to: null });
              }}
              onOpen={setOpened}
            />
          )}
          {events.data === undefined ? null : (
            <CursorPager
              shown={items.length}
              totalCount={events.data.totalCount}
              limit={params.limit}
              atFirstPage={params.cursor === null}
              hasPrevious={trail.length > 0}
              nextCursor={nextCursor}
              loading={events.isFetching}
              onFirst={() => {
                go({ ...params, cursor: null }, []);
              }}
              onPrevious={() => {
                go({ ...params, cursor: trail.at(-1) ?? null }, trail.slice(0, -1));
              }}
              onNext={() => {
                if (nextCursor !== null) {
                  go({ ...params, cursor: nextCursor }, [...trail, params.cursor]);
                }
              }}
              onLimit={(limit) => {
                restart({ limit });
              }}
            />
          )}
        </Flex>
      </Card>
      <AuditDetailModal
        event={opened}
        onClose={() => {
          setOpened(null);
        }}
      />
    </section>
  );
}
