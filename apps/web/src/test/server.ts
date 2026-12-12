import { http, HttpResponse } from "msw";
import { setupServer } from "msw/node";
import type { components } from "../shared/api/schema";

const API = "*/api/v1";

type Usage = components["schemas"]["UsageResponse"];
type Overview = components["schemas"]["OverviewResponse"];
type StorageCapacity = components["schemas"]["StorageCapacity"];
type TwoFactorStatus = components["schemas"]["TwoFactorStatus"];
type TrustedDeviceList = components["schemas"]["TrustedDeviceList"];
type EffectiveSettings = components["schemas"]["EffectiveSettings"];

/**
 * What the app shell asks for on every signed-in page (storage in the
 * sider, the overview, settings), answered with empty figures. These are the
 * server's initial handlers, so they survive `resetHandlers()`; a test that
 * cares about one of them overrides it with `server.use(...)`.
 */
export const shellHandlers = [
  http.get(`${API}/profile/usage`, () =>
    HttpResponse.json({
      effectiveMaxFileSizeBytes: null,
      myFilesBytes: 0,
      quotaBytes: null,
      receivedBytes: 0,
      reservedBytes: 0,
      usedBytes: 0,
      usedBytesExact: true,
    } satisfies Usage),
  ),
  http.get(`${API}/profile/overview`, () =>
    HttpResponse.json({
      activeReceiveLinks: 0,
      activeShares: 0,
      fileCount: 0,
      filesAddedLast7Days: 0,
      folderCount: 0,
      receivedFiles: 0,
      receivedLast7Days: 0,
      shareDownloads: 0,
      shareViews: 0,
      sharesExpiringSoon: 0,
    } satisfies Overview),
  ),
  http.get(`${API}/files/recent`, () => HttpResponse.json([])),
  http.get(`${API}/shares`, () => HttpResponse.json({ items: [], nextCursor: null })),
  http.get(`${API}/admin/storage`, () =>
    HttpResponse.json({
      availableBytes: null,
      provider: "local",
      totalBytes: null,
      usedBytes: null,
    } satisfies StorageCapacity),
  ),
  http.get(`${API}/auth/2fa`, () =>
    HttpResponse.json({
      enabled: false,
      enrolledAt: null,
      backupCodesRemaining: 0,
      requiredByPolicy: false,
      canDisable: true,
    } satisfies TwoFactorStatus),
  ),
  http.get(`${API}/auth/trusted-devices`, () =>
    HttpResponse.json({
      items: [],
      nextCursor: null,
      policy: { durationDays: 30, enabled: true },
      totalCount: 0,
    } satisfies TrustedDeviceList),
  ),
  http.get(`${API}/settings/effective`, () =>
    HttpResponse.json({
      aliasPattern: "^[A-Za-z0-9_-]{3,64}$",
      linkMailEnabled: true,
      maxConcurrentTransfers: 3,
      maxFileSizeBytes: null,
      maxPublicLinkLifetimeDays: null,
      reverseShareDefaultMaxTotalBytes: 1024 * 1024 * 1024,
      passwordMinLength: 8,
      publicLinkPasswordMinLength: 8,
      quotaBytes: null,
      receivedRetentionMaxDays: null,
      smtpConfigured: false,
      storageProvider: "local",
      trustedDeviceDurationDays: 30,
      trustedDevicesEnabled: true,
      twoFactorRequired: false,
    } satisfies EffectiveSettings),
  ),
];

export const server = setupServer(...shellHandlers);
