// Copyright © Aptos Foundation
// SPDX-License-Identifier: Apache-2.0

use crate::{
    block_storage::tracing::{observe_block, BlockStage},
};
use aptos_consensus_types::{common::Round, pipelined_block::PipelinedBlock};
use aptos_reliable_broadcast::DropGuard;
use aptos_types::randomness::{FullRandMetadata, Randomness};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use crate::rand::rand_gen::OrderedBlocks;

/// Maintain the ordered blocks received from consensus and corresponding randomness
pub struct QueueItem {
    ordered_blocks: OrderedBlocks,
    offsets_by_round: HashMap<Round, usize>,
    num_undecided_blocks: usize,
    broadcast_handle: Option<Vec<DropGuard>>,
}

impl QueueItem {
    pub fn new(ordered_blocks: OrderedBlocks, broadcast_handle: Option<Vec<DropGuard>>) -> Self {
        let len = ordered_blocks.ordered_blocks.len();
        assert!(len > 0);
        let offsets_by_round: HashMap<Round, usize> = ordered_blocks
            .ordered_blocks
            .iter()
            .enumerate()
            .map(|(idx, b)| (b.round(), idx))
            .collect();
        Self {
            ordered_blocks,
            offsets_by_round,
            num_undecided_blocks: len,
            broadcast_handle,
        }
    }

    pub fn num_blocks(&self) -> usize {
        self.blocks().len()
    }

    #[allow(clippy::unwrap_used)]
    pub fn first_round(&self) -> u64 {
        self.blocks().first().unwrap().block().round()
    }

    pub fn offset(&self, round: Round) -> usize {
        *self
            .offsets_by_round
            .get(&round)
            .expect("Round should be in the queue")
    }

    pub fn num_undecided(&self) -> usize {
        self.num_undecided_blocks
    }

    pub fn all_rand_metadata(&self) -> Vec<FullRandMetadata> {
        self.blocks()
            .iter()
            .map(|block| FullRandMetadata::from(block.block()))
            .collect()
    }

    pub fn set_randomness(&mut self, round: Round, rand: Randomness) -> bool {
        let offset = self.offset(round);
        if !self.blocks()[offset].has_randomness() {
            observe_block(
                self.blocks()[offset].timestamp_usecs(),
                BlockStage::RAND_ADD_DECISION,
            );
            self.blocks_mut()[offset].set_randomness(rand);
            self.num_undecided_blocks -= 1;
            true
        } else {
            false
        }
    }

    fn blocks(&self) -> &[Arc<PipelinedBlock>] {
        &self.ordered_blocks.ordered_blocks
    }

    fn blocks_mut(&mut self) -> &mut [Arc<PipelinedBlock>] {
        &mut self.ordered_blocks.ordered_blocks
    }
}

/// Maintain ordered blocks that have pending randomness
pub struct BlockQueue {
    queue: BTreeMap<Round, QueueItem>,
}
impl BlockQueue {
    pub fn new() -> Self {
        Self {
            queue: BTreeMap::new(),
        }
    }

    pub fn queue(&self) -> &BTreeMap<Round, QueueItem> {
        &self.queue
    }

    pub fn push_back(&mut self, item: QueueItem) {
        for block in item.blocks() {
            observe_block(block.timestamp_usecs(), BlockStage::RAND_ENTER);
        }
        assert!(self.queue.insert(item.first_round(), item).is_none());
    }

    /// Dequeue all ordered blocks prefix that have randomness
    /// Unwrap is safe because the queue is not empty
    #[allow(clippy::unwrap_used)]
    pub fn dequeue_rand_ready_prefix(&mut self) -> Vec<OrderedBlocks> {
        let mut rand_ready_prefix = vec![];
        while let Some((_starting_round, item)) = self.queue.first_key_value() {
            if item.num_undecided() == 0 {
                let (_, item) = self.queue.pop_first().unwrap();
                for block in item.blocks() {
                    observe_block(block.timestamp_usecs(), BlockStage::RAND_READY);
                }
                let QueueItem { ordered_blocks, .. } = item;
                debug_assert!(ordered_blocks
                    .ordered_blocks
                    .iter()
                    .all(|block| block.has_randomness()));
                rand_ready_prefix.push(ordered_blocks);
            } else {
                break;
            }
        }
        rand_ready_prefix
    }

    /// Return the `QueueItem` that contains the given round, if exists.
    pub fn item_mut(&mut self, round: Round) -> Option<&mut QueueItem> {
        self.queue
            .range_mut(0..=round)
            .last()
            .map(|(_, item)| item)
            .filter(|item| item.offsets_by_round.contains_key(&round))
    }

    /// Update the corresponding block's randomness, return true if updated successfully
    pub fn set_randomness(&mut self, round: Round, randomness: Randomness) -> bool {
        if let Some(item) = self.item_mut(round) {
            item.set_randomness(round, randomness)
        } else {
            false
        }
    }
}
