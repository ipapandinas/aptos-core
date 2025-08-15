// Copyright © Aptos Foundation
// SPDX-License-Identifier: Apache-2.0

use crate::error::StateSyncError;
use anyhow::Result;
use aptos_consensus_types::{
    pipelined_block::PipelinedBlock, wrapped_ledger_info::WrappedLedgerInfo,
};
use aptos_types::ledger_info::LedgerInfoWithSignatures;
use async_trait::async_trait;
use std::sync::Arc;
use aptos_consensus_types::common::ExecutorResult;
use move_core_types::account_address::AccountAddress;
use crate::network::IncomingCommitRequest;

#[async_trait]
pub trait TExecutionClient: Send + Sync {
    async fn sync_to_target(&self, target: LedgerInfoWithSignatures) -> Result<(), StateSyncError>;

    async fn finalize_order(
        &self,
        blocks: Vec<Arc<PipelinedBlock>>,
        ordered_proof: WrappedLedgerInfo,
    ) -> ExecutorResult<()>;

    fn send_commit_msg(
        &self,
        peer_id: AccountAddress,
        commit_msg: IncomingCommitRequest,
    ) -> Result<()>;

    async fn start_epoch(&self);

    async fn end_epoch(&self);
}

pub struct DummyExecutionClient;

#[async_trait]
impl TExecutionClient for DummyExecutionClient {
    async fn sync_to_target(
        &self,
        _target: LedgerInfoWithSignatures,
    ) -> Result<(), StateSyncError> {
        Ok(())
    }

    async fn finalize_order(
        &self,
        _blocks: Vec<Arc<PipelinedBlock>>,
        _ordered_proof: WrappedLedgerInfo,
    ) -> ExecutorResult<()> {
        Ok(())
    }

    fn send_commit_msg(&self, _: AccountAddress, _: IncomingCommitRequest) -> Result<()> {
        Ok(())
    }

    async fn start_epoch(&self) {}

    async fn end_epoch(&self) {}
}