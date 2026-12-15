use std::time::Duration;

use super::service::BackupService;
use crate::domain::clock::Clock;
use crate::infra::db::DbPools;
use crate::infra::jobs::claim::Enqueued;
use crate::infra::jobs::recurring::Recurring;
use crate::infra::jobs::{ClaimedJob, Idempotency, JobKind, JobPayload, JobsError, Registry};

/// How often the schedule is looked at; a backup is taken only when due.
pub const BACKUPS_CHECK_PERIOD: Duration = Duration::from_secs(60 * 60);

fn recurring() -> Result<Recurring, JobsError> {
    Recurring::new(JobKind::BackupsRun, BACKUPS_CHECK_PERIOD)
        .map_err(|_| JobsError::CorruptRow("backups_check_period"))
}

pub fn register_jobs(registry: Registry, service: BackupService) -> Registry {
    registry.register(
        JobKind::BackupsRun,
        Idempotency::key("backups.run writes a backup only when the newest automatic one is due"),
        move |job: ClaimedJob| {
            let service = service.clone();
            async move { run(job, service).await }
        },
    )
}

/// Starts the hourly chain once; every run schedules the next.
pub async fn ensure_scheduled(pools: &DbPools, clock: &dyn Clock) -> Result<Enqueued, JobsError> {
    let recurring = recurring()?;
    pools
        .write_tx(clock, "backups.schedule_run", async |tx| {
            let live: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE kind = ?1 AND state IN ('pending', 'claimed'))",
            )
            .bind(JobKind::BackupsRun.as_str())
            .fetch_one(tx.executor())
            .await?;
            if live {
                return Ok(Enqueued::Deduplicated);
            }
            recurring
                .schedule_successor(tx, clock, &JobPayload::empty())
                .await
        })
        .await
}

async fn run(_job: ClaimedJob, service: BackupService) -> anyhow::Result<()> {
    let outcome = service.run_due().await;
    if let Err(error) = &outcome {
        tracing::warn!(
            error_kind = error.kind(),
            "the scheduled backup failed; the job runtime retries it"
        );
    }
    let clock = service.clock();
    let recurring = recurring()?;
    service
        .pools()
        .write_tx(clock, "backups.schedule_next", async |tx| {
            recurring
                .schedule_successor(tx, clock, &JobPayload::empty())
                .await
        })
        .await?;
    outcome.map_err(anyhow::Error::from)
}
