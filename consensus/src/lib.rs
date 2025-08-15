// Copyright © Aptos Foundation
// Parts of the project are originally copyright © Meta Platforms, Inc.
// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

//! Consensus for the Aptos Core blockchain
//!
//! The consensus protocol implemented is AptosBFT (based on
//! [DiemBFT](https://developers.diem.com/papers/diem-consensus-state-machine-replication-in-the-diem-blockchain/2021-08-17.pdf)).

#[macro_use(defer)]
extern crate scopeguard;

extern crate core;

mod block_storage;
mod commit_reliable_broadcast;
mod consensusdb;
mod epoch_manager;
mod error;
mod execution_client;
mod liveness;
mod logging;
mod metrics_safety_rules;
mod network;
mod payload_client;
mod pending_order_votes;
mod pending_votes;
pub mod persistent_liveness_storage;
pub mod quorum_store;
mod recovery_manager;
mod round_manager;
pub mod util;

/// AptosBFT implementation
pub mod consensus_provider;
/// Required by the telemetry service
pub mod counters;
/// AptosNet interface.
pub mod network_interface;
mod payload_manager;
mod config;

use aptos_crypto::HashValue;
use aptos_metrics_core::IntGauge;
use aptos_schemadb::{AptosDbError, DbResult};
use aptos_types::{epoch_change::EpochChangeProof, ledger_info::LedgerInfoWithSignatures, proof::TransactionAccumulatorSummary, state_proof::StateProof, transaction::Version};
use aptos_types::contract_event::EventWithVersion;
pub use consensusdb::create_checkpoint;
/// Required by the smoke tests
pub use consensusdb::CONSENSUS_DB_NAME;
pub use quorum_store::quorum_store_db::QUORUM_STORE_DB_NAME;

pub struct IntGaugeGuard {
    gauge: IntGauge,
}

impl IntGaugeGuard {
    fn new(gauge: IntGauge) -> Self {
        gauge.inc();
        Self { gauge }
    }
}

impl Drop for IntGaugeGuard {
    fn drop(&mut self) {
        self.gauge.dec();
    }
}

/// Helper function to record metrics for external calls.
/// Include call counts, time, and whether it's inside or not (1 or 0).
/// It assumes a OpMetrics defined as OP_COUNTERS in crate::counters;
#[macro_export]
macro_rules! monitor {
    ($name:literal, $fn:expr) => {{
        use $crate::{counters::OP_COUNTERS, IntGaugeGuard};
        let _timer = OP_COUNTERS.timer($name);
        let _guard = IntGaugeGuard::new(OP_COUNTERS.gauge(concat!($name, "_running")));
        $fn
    }};
}

pub trait DbReader: Send + Sync {
    fn get_latest_ledger_info_version(&self) -> DbResult<Version> {
        self.get_latest_ledger_info()
            .map(|li| li.ledger_info().version())
    }

    /// Gets the transaction accumulator root hash at specified version.
    /// Caller must guarantee the version is not greater than the latest version.
    fn get_accumulator_root_hash(&self, _version: Version) -> DbResult<HashValue>;

    /// See `AptosDB::get_latest_block_events`.
    fn get_latest_block_events(&self, num_events: usize) -> DbResult<Vec<EventWithVersion>>;

    /// Returns proof of new state relative to version known to client
    fn get_state_proof(&self, known_version: u64) -> DbResult<StateProof>;

    fn get_accumulator_summary(
        &self,
        ledger_version: Version,
    ) -> DbResult<TransactionAccumulatorSummary>;

    fn get_epoch_ending_ledger_infos(
        &self,
        start_epoch: u64,
        end_epoch: u64,
    ) -> DbResult<EpochChangeProof>;

    /// Returns the latest ledger info, if any.
    fn get_latest_ledger_info_option(&self) -> DbResult<Option<LedgerInfoWithSignatures>>;

    /// Returns the latest ledger info.
    fn get_latest_ledger_info(&self) -> DbResult<LedgerInfoWithSignatures> {
        self.get_latest_ledger_info_option().and_then(|opt| {
            opt.ok_or_else(|| AptosDbError::Other("Latest LedgerInfo not found.".to_string()))
        })
    }
}