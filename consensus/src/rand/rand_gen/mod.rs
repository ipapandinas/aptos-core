// Copyright © Aptos Foundation
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;
use futures_channel::oneshot;
use aptos_consensus_types::common::Round;
use aptos_consensus_types::pipelined_block::PipelinedBlock;
use aptos_types::ledger_info::LedgerInfoWithSignatures;

pub mod block_queue;
pub mod network_messages;
pub mod rand_store;
pub mod types;

pub mod aug_data_store;
pub mod rand_manager;
pub mod reliable_broadcast_state;
pub mod storage;

#[derive(Debug, Default)]
pub struct ResetAck {}

pub enum ResetSignal {
    Stop,
    TargetRound(u64),
}

pub struct ResetRequest {
    pub tx: oneshot::Sender<ResetAck>,
    pub signal: ResetSignal,
}

pub struct OrderedBlocks {
    pub ordered_blocks: Vec<Arc<PipelinedBlock>>,
    pub ordered_proof: LedgerInfoWithSignatures,
}

impl OrderedBlocks {
    pub fn latest_round(&self) -> Round {
        self.ordered_blocks
            .last()
            .expect("OrderedBlocks empty.")
            .round()
    }
}