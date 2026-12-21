//! Ingestion consumer: reads messages from the Redis stream and processes them.

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use common_messaging::{Delivery, StreamClient};
use tokio::{sync::Semaphore, task::JoinSet};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use crate::{
    services::ingestion_service::{self, IngestionDeps},
    workers::supervisor::panic_payload_message,
};

const BACKOFF: Duration = Duration::from_secs(1);

/// Jobs currently being processed by this process. Read by the heartbeat.
/// One consumer runs per worker process, so a process-wide counter is enough.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// Number of deliveries this process is processing right now.
pub fn jobs_in_flight() -> usize {
    IN_FLIGHT.load(Ordering::Relaxed)
}

/// Decrements [`IN_FLIGHT`] on drop, so a panicking job still releases its count.
struct InFlightGuard;

impl InFlightGuard {
    fn new() -> Self {
        IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
    }
}

pub async fn run(deps: Arc<IngestionDeps>, streams: Arc<StreamClient>, cancel: CancellationToken) {
    let concurrency = deps.state.config.ingestion.worker_concurrency.max(1);
    let slots = Arc::new(Semaphore::new(concurrency));
    let mut reclaim_interval = tokio::time::interval(Duration::from_secs(30));
    reclaim_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut reclaim_cursor = "0-0".to_string();
    let mut in_flight: JoinSet<()> = JoinSet::new();

    info!(concurrency, "ingestion consumer started");

    loop {
        tokio::select! {
            biased;

            _ = cancel.cancelled() => break,

            Some(res) = in_flight.join_next(), if !in_flight.is_empty() => {
                drain_join_result(res);
            }

            _ = reclaim_interval.tick() => {
                let free = slots.available_permits();
                if free > 0 {
                    let min_idle_ms = deps.state.config.ingestion.job_lease_secs * 1000;
                    let reclaim_res = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => break,
                        res = streams.reclaim(&deps.worker_id, min_idle_ms, &reclaim_cursor, free) => res,
                    };
                    match reclaim_res {
                        Ok((next_cursor, deliveries)) => {
                            reclaim_cursor = next_cursor;
                            if !dispatch_deliveries(
                                &mut in_flight,
                                &deps,
                                &streams,
                                &slots,
                                None,
                                deliveries,
                                &cancel,
                            )
                            .await
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            warn!(error = %e, "failed to reclaim stream entries");
                        }
                    }
                }
            }

            permit = slots.clone().acquire_owned() => {
                let permit = match permit {
                    Ok(p) => p,
                    Err(_) => break, // semaphore closed
                };

                let free = slots.available_permits() + 1; // including the permit we just acquired
                let read_res = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        drop(permit);
                        break;
                    }
                    res = streams.read(&deps.worker_id, free) => res,
                };
                match read_res {
                    Ok(deliveries) if deliveries.is_empty() => {
                        drop(permit);
                    }
                    Ok(deliveries) => {
                        if !dispatch_deliveries(
                            &mut in_flight,
                            &deps,
                            &streams,
                            &slots,
                            Some(permit),
                            deliveries,
                            &cancel,
                        )
                        .await
                        {
                            break;
                        }
                    }
                    Err(e) => {
                        warn!(error = %e, "stream read failed, backing off");
                        drop(permit);
                        tokio::select! {
                            _ = cancel.cancelled() => break,
                            _ = tokio::time::sleep(BACKOFF) => {}
                        }
                    }
                }
            }
        }
    }

    if !in_flight.is_empty() {
        info!(
            pending = in_flight.len(),
            "ingestion consumer draining in-flight deliveries"
        );
    }
    while let Some(res) = in_flight.join_next().await {
        drain_join_result(res);
    }
    info!("ingestion consumer stopped");
}

async fn dispatch_deliveries(
    in_flight: &mut JoinSet<()>,
    deps: &Arc<IngestionDeps>,
    streams: &Arc<StreamClient>,
    slots: &Arc<Semaphore>,
    mut preacquired_permit: Option<tokio::sync::OwnedSemaphorePermit>,
    deliveries: Vec<Delivery>,
    cancel: &CancellationToken,
) -> bool {
    for delivery in deliveries {
        let permit = match preacquired_permit.take() {
            Some(p) => p,
            None => tokio::select! {
                biased;
                _ = cancel.cancelled() => return false,
                p = slots.clone().acquire_owned() => match p {
                    Ok(p) => p,
                    Err(_) => return false,
                }
            },
        };
        spawn_delivery(in_flight, deps, streams, permit, delivery);
    }
    true
}

fn drain_join_result(res: Result<(), tokio::task::JoinError>) {
    if let Err(e) = res {
        if e.is_panic() {
            let payload = e.into_panic();
            error!(
                panic = panic_payload_message(payload.as_ref()),
                "delivery task panicked"
            );
        } else if !e.is_cancelled() {
            warn!(error = %e, "delivery task aborted unexpectedly");
        }
    }
}

fn spawn_delivery(
    in_flight: &mut JoinSet<()>,
    deps: &Arc<IngestionDeps>,
    streams: &Arc<StreamClient>,
    permit: tokio::sync::OwnedSemaphorePermit,
    delivery: Delivery,
) {
    let deps = deps.clone();
    let streams = streams.clone();
    let stream_id = delivery.stream_id;

    in_flight.spawn(async move {
        let _permit = permit;
        let _in_flight = InFlightGuard::new();
        match delivery.event {
            Err(e) => {
                warn!(stream_id = %stream_id, error = %e, "poison message in stream");
                let _ = streams.ack(&[stream_id]).await;
            }
            Ok(event) => {
                let outcome = ingestion_service::process(&deps, &event).await;
                if outcome.should_ack() {
                    if let Err(e) = streams.ack(std::slice::from_ref(&stream_id)).await {
                        warn!(stream_id = %stream_id, error = %e, "failed to ack stream message");
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_flight_guard_counts_up_and_down() {
        let before = jobs_in_flight();
        let a = InFlightGuard::new();
        let b = InFlightGuard::new();
        assert!(jobs_in_flight() >= before + 2);
        drop(a);
        drop(b);
        // Other tests may hold guards concurrently, so only check we returned
        // to at most the starting value plus anything they added.
        assert!(jobs_in_flight() < before + 2);
    }
}
