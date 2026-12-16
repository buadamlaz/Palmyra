use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::domain::clock::Clock;
use crate::domain::time::Timestamp;
use crate::features::audit::service as audit_service;
use crate::features::auth::sessions;
use crate::features::backups::job as backups_job;
use crate::features::quota::reconcile as quota_reconcile;
use crate::features::transfers::finalize;
use crate::features::transfers::reaper as transfer_reaper;
use crate::features::transfers::s3::reapers as s3_reapers;
use crate::infra::db::{DbPools, InstanceId};
use crate::infra::jobs::claim::{Enqueued, MAX_ROWS_PER_TX};
use crate::infra::jobs::prune_tokens;
use crate::infra::jobs::JobsError;
use crate::storage::lifecycle::sweep as orphan_sweep;

pub const JOBS_STEP: &str = "jobs";
pub const QUOTA_SCHEDULE_STEP: &str = "quota.schedule_reconcile";
pub const BACKUPS_SCHEDULE_STEP: &str = "backups.schedule_run";
pub const TOKENS_PRUNE_STEP: &str = "tokens.schedule_prune";
pub const ORPHAN_SWEEP_STEP: &str = "storage.schedule_orphan_sweep";
pub const SESSIONS_PRUNE_STEP: &str = "sessions.schedule_prune";
pub const AUDIT_RETENTION_STEP: &str = "audit.schedule_retention";
pub const TUS_LEASES_STEP: &str = "tus.release_orphan_leases";
pub const FINALIZE_REDRIVE_STEP: &str = "transfers.finalize_redrive";
pub const TUS_EXPIRE_STEP: &str = "tus.schedule_expire_stale";
pub const S3_REAPERS_STEP: &str = "s3.schedule_multipart_reapers";

const REQUEUE_STALE_CLAIMS: &str = "UPDATE jobs
        SET state = 'pending', claimed_by = NULL, lease_expires_at = NULL, updated_at = ?1
      WHERE id IN (SELECT id FROM jobs
                    WHERE state = 'claimed'
                      AND (lease_expires_at <= ?1
                           OR substr(claimed_by, 1, length(?2)) <> ?2)
                    LIMIT ?3)";

const RELEASE_ORPHAN_TUS_LEASES: &str = "UPDATE tus_uploads
        SET locked_by = NULL, lock_expires_at = NULL
      WHERE id IN (SELECT id FROM tus_uploads
                    WHERE locked_by IS NOT NULL
                      AND locked_by <> ?1
                      AND state IN ('created', 'in_progress')
                    LIMIT ?2)";

pub type StepFuture = Pin<Box<dyn Future<Output = Result<u64, ReconcileError>> + Send>>;
type StepFn = Arc<dyn Fn(ReconcileContext) -> StepFuture + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconcileError {
    code: &'static str,
    detail: String,
}

impl ReconcileError {
    pub fn new(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    pub const fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for ReconcileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

impl std::error::Error for ReconcileError {}

#[derive(Clone)]
pub struct RedriveStarter(Arc<dyn Fn() -> StepFuture + Send + Sync>);

impl RedriveStarter {
    pub fn new(start: impl Fn() -> StepFuture + Send + Sync + 'static) -> Self {
        Self(Arc::new(start))
    }
}

#[derive(Clone)]
pub struct ReconcileContext {
    pools: DbPools,
    clock: Arc<dyn Clock>,
    instance: InstanceId,
    redrive: Option<RedriveStarter>,
}

impl ReconcileContext {
    pub const fn new(pools: DbPools, clock: Arc<dyn Clock>, instance: InstanceId) -> Self {
        Self {
            pools,
            clock,
            instance,
            redrive: None,
        }
    }

    #[must_use]
    pub fn with_redrive(mut self, redrive: RedriveStarter) -> Self {
        self.redrive = Some(redrive);
        self
    }
}

#[derive(Clone)]
struct Step {
    id: &'static str,
    run: StepFn,
}

#[derive(Clone, Default)]
pub struct ReconcileRegistry {
    steps: Vec<Step>,
}

impl ReconcileRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn production() -> Self {
        Self::new()
            .register(JOBS_STEP, jobs_step)
            .register(QUOTA_SCHEDULE_STEP, quota_schedule_step)
            .register(TUS_LEASES_STEP, tus_leases_step)
            .register(FINALIZE_REDRIVE_STEP, finalize_redrive_step)
            .register(TUS_EXPIRE_STEP, tus_expire_step)
            .register(S3_REAPERS_STEP, s3_reapers_step)
            .register(BACKUPS_SCHEDULE_STEP, backups_schedule_step)
            .register(TOKENS_PRUNE_STEP, tokens_prune_step)
            .register(ORPHAN_SWEEP_STEP, orphan_sweep_step)
            .register(SESSIONS_PRUNE_STEP, sessions_prune_step)
            .register(AUDIT_RETENTION_STEP, audit_retention_step)
    }

    #[must_use]
    pub fn register(
        mut self,
        id: &'static str,
        step: impl Fn(ReconcileContext) -> StepFuture + Send + Sync + 'static,
    ) -> Self {
        assert!(
            self.steps.iter().all(|existing| existing.id != id),
            "reconcile step {id} is registered more than once"
        );
        self.steps.push(Step {
            id,
            run: Arc::new(step),
        });
        self
    }

    pub async fn run(&self, context: &ReconcileContext) -> ReconcileReport {
        let mut outcomes = Vec::with_capacity(self.steps.len());
        for step in &self.steps {
            let result = (step.run)(context.clone()).await;
            match &result {
                Ok(rows) => tracing::info!(
                    step = step.id,
                    rows,
                    "startup reconciliation step completed"
                ),
                Err(error) => tracing::warn!(
                    step = step.id,
                    error_code = error.code(),
                    "startup reconciliation step failed"
                ),
            }
            outcomes.push(StepOutcome {
                #[cfg(test)]
                id: step.id,
                result,
            });
        }
        ReconcileReport { outcomes }
    }
}

impl fmt::Debug for ReconcileRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.steps.iter().map(|step| step.id))
            .finish()
    }
}

#[derive(Debug)]
pub struct StepOutcome {
    #[cfg(test)]
    id: &'static str,
    result: Result<u64, ReconcileError>,
}

#[derive(Debug)]
pub struct ReconcileReport {
    outcomes: Vec<StepOutcome>,
}

impl ReconcileReport {
    pub fn steps(&self) -> usize {
        self.outcomes.len()
    }

    pub fn failed(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.result.is_err())
            .count()
    }

    pub fn requeued(&self) -> u64 {
        self.outcomes
            .iter()
            .filter_map(|outcome| outcome.result.as_ref().ok().copied())
            .sum()
    }

    #[cfg(test)]
    pub fn outcome(&self, id: &str) -> Option<&Result<u64, ReconcileError>> {
        self.outcomes
            .iter()
            .find(|outcome| outcome.id == id)
            .map(|outcome| &outcome.result)
    }
}

fn tokens_prune_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        scheduled(prune_tokens::ensure_scheduled(&context.pools, context.clock.as_ref()).await)
    })
}

fn orphan_sweep_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        scheduled(orphan_sweep::ensure_scheduled(&context.pools, context.clock.as_ref()).await)
    })
}

fn sessions_prune_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        scheduled(sessions::ensure_prune_scheduled(&context.pools, context.clock.as_ref()).await)
    })
}

fn audit_retention_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        match audit_service::ensure_retention_scheduled(&context.pools, context.clock.as_ref())
            .await
        {
            Ok(Enqueued::Inserted(_)) => Ok(1),
            Ok(Enqueued::Deduplicated) => Ok(0),
            Err(error) => Err(ReconcileError::new(error.kind(), error.to_string())),
        }
    })
}

/// One job queued, or none when that run was already there.
fn scheduled(outcome: Result<Enqueued, JobsError>) -> Result<u64, ReconcileError> {
    match outcome {
        Ok(Enqueued::Inserted(_)) => Ok(1),
        Ok(Enqueued::Deduplicated) => Ok(0),
        Err(error) => Err(ReconcileError::new(error.kind(), error.to_string())),
    }
}

fn backups_schedule_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        match backups_job::ensure_scheduled(&context.pools, context.clock.as_ref()).await {
            Ok(Enqueued::Inserted(_)) => Ok(1),
            Ok(Enqueued::Deduplicated) => Ok(0),
            Err(error) => Err(ReconcileError::new(error.kind(), error.to_string())),
        }
    })
}

fn quota_schedule_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        match quota_reconcile::ensure_scheduled(&context.pools, context.clock.as_ref()).await {
            Ok(Enqueued::Inserted(_)) => Ok(1),
            Ok(Enqueued::Deduplicated) => Ok(0),
            Err(error) => Err(ReconcileError::new(error.kind(), error.to_string())),
        }
    })
}

// Runs only after the exclusive instance lock is held: that lock proves the
// previous single-host writer is gone, so a lease naming any other holder is
// orphaned. Only the two lease columns change; offsets, staging, sessions and
// reservations are left to the accepted min(db_offset, fstat) reconciliation.
fn tus_leases_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        release_orphan_tus_leases(&context)
            .await
            .map_err(|error| ReconcileError::new(error.kind(), error.to_string()))
    })
}

async fn release_orphan_tus_leases(context: &ReconcileContext) -> Result<u64, JobsError> {
    let instance = context.instance.to_string();
    let mut released = 0_u64;
    loop {
        let batch = context
            .pools
            .write_tx(
                context.clock.as_ref(),
                "tus.reconcile_orphan_leases",
                async |tx| {
                    let updated = sqlx::query(RELEASE_ORPHAN_TUS_LEASES)
                        .bind(instance.as_str())
                        .bind(i64::from(MAX_ROWS_PER_TX))
                        .execute(tx.executor())
                        .await?;
                    Ok::<_, JobsError>(updated.rows_affected())
                },
            )
            .await?;
        released = released.saturating_add(batch);
        if batch < u64::from(MAX_ROWS_PER_TX) {
            return Ok(released);
        }
    }
}

fn tus_expire_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        match transfer_reaper::ensure_scheduled(&context.pools, context.clock.as_ref()).await {
            Ok(Enqueued::Inserted(_)) => Ok(1),
            Ok(Enqueued::Deduplicated) => Ok(0),
            Err(error) => Err(ReconcileError::new(error.kind(), error.to_string())),
        }
    })
}

fn s3_reapers_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        s3_reapers::schedule_startup(&context.pools, context.clock.as_ref(), context.instance)
            .await
            .map_err(|error| ReconcileError::new(error.kind(), error.to_string()))
    })
}

fn finalize_redrive_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        match &context.redrive {
            Some(starter) => (starter.0)().await,
            None => finalize::pending_redrive(&context.pools, context.clock.as_ref())
                .await
                .map_err(|error| ReconcileError::new(error.kind(), error.to_string())),
        }
    })
}

fn jobs_step(context: ReconcileContext) -> StepFuture {
    Box::pin(async move {
        requeue_stale_claims(&context)
            .await
            .map_err(|error| ReconcileError::new(error.kind(), error.to_string()))
    })
}

async fn requeue_stale_claims(context: &ReconcileContext) -> Result<u64, JobsError> {
    let now = Timestamp::try_from(context.clock.now())?;
    let instance = format!("{}#", context.instance);
    let mut requeued = 0_u64;
    loop {
        let batch = context
            .pools
            .write_tx(
                context.clock.as_ref(),
                "jobs.reconcile_stale_claims",
                async |tx| {
                    let updated = sqlx::query(REQUEUE_STALE_CLAIMS)
                        .bind(now.to_string())
                        .bind(instance.as_str())
                        .bind(i64::from(MAX_ROWS_PER_TX))
                        .execute(tx.executor())
                        .await?;
                    Ok::<_, JobsError>(updated.rows_affected())
                },
            )
            .await?;
        requeued = requeued.saturating_add(batch);
        if batch < u64::from(MAX_ROWS_PER_TX) {
            return Ok(requeued);
        }
    }
}

#[cfg(test)]
mod tests;
