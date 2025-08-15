// Copyright © Aptos Foundation
// Parts of the project are originally copyright © Meta Platforms, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Interface between Consensus and Network layers.

use crate::{
    quorum_store::types::{Batch, BatchMsg, BatchRequest, BatchResponse},
};
use aptos_consensus_types::{
    block_retrieval::{BlockRetrievalRequest, BlockRetrievalRequestV1, BlockRetrievalResponse},
    epoch_retrieval::EpochRetrievalRequest,
    order_vote_msg::OrderVoteMsg,
    pipeline::{commit_decision::CommitDecision, commit_vote::CommitVote},
    proof_of_store::{ProofOfStoreMsg, SignedBatchInfoMsg},
    proposal_msg::ProposalMsg,
    round_timeout::RoundTimeoutMsg,
    sync_info::SyncInfo,
    vote_msg::VoteMsg,
};
use aptos_network::{
    application::{error::Error, interface::NetworkClientInterface},
    ProtocolId,
};
use aptos_types::{epoch_change::EpochChangeProof, PeerId};
use bytes::Bytes;
pub use crate::commit_reliable_broadcast::CommitMessage;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{collections::HashMap, fmt, time::Duration};
use std::str::FromStr;
use aptos_short_hex_str::AsShortHexStr;
use strum_macros::EnumIter;

/// A representation of the network being used in communication.
/// There should only be one of each NetworkId used for a single node (except for NetworkId::Public),
/// and handshakes should verify that the NetworkId being used is the same during a handshake,
/// to effectively ensure communication is restricted to a network.  Network should be checked that
/// it is not the `DEFAULT_NETWORK`
#[derive(Clone, Copy, Eq, Hash, PartialEq, PartialOrd, Ord, EnumIter)]
#[repr(u8)]
pub enum NetworkId {
    Validator = 0,
    Vfn = 3,
    Public = 4,
}

// This serializer is here for backwards compatibility with the old version, once all nodes have the
// new format, we can do a migration path towards the current representations
impl Serialize for NetworkId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename = "NetworkId", rename_all = "snake_case")]
        enum ConvertNetworkId {
            Validator,
            Public,
            Private(String),
        }

        let converted = match self {
            NetworkId::Validator => ConvertNetworkId::Validator,
            NetworkId::Public => ConvertNetworkId::Public,
            // TODO: Once all validators & VFNs are on this version, convert to using new serialization as number
            NetworkId::Vfn => ConvertNetworkId::Private(VFN_NETWORK.to_string()),
        };

        converted.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NetworkId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename = "NetworkId", rename_all = "snake_case")]
        enum ConvertNetworkId {
            Validator,
            Public,
            #[allow(dead_code)]
            Private(String),
            // These are here for migration, since both need to have their representation changed
            // in the 2nd step of migration, we can move to these identifiers
            Vfn,
            NewPublic,
        }

        // A hack around NetworkId to convert the old type to the new version
        match ConvertNetworkId::deserialize(deserializer)? {
            ConvertNetworkId::Validator => Ok(NetworkId::Validator),
            ConvertNetworkId::Public => Ok(NetworkId::Public),
            ConvertNetworkId::Vfn => Ok(NetworkId::Vfn),
            ConvertNetworkId::NewPublic => Ok(NetworkId::Public),
            // Technically, there could be a different private network, but it isn't used right now
            ConvertNetworkId::Private(_) => Ok(NetworkId::Vfn),
        }
    }
}

/// Default needed to handle downstream structs that use `Default`
impl Default for NetworkId {
    fn default() -> NetworkId {
        NetworkId::Public
    }
}

impl fmt::Debug for NetworkId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for NetworkId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const VFN_NETWORK: &str = "vfn";

impl NetworkId {
    pub fn is_public_network(&self) -> bool {
        self == &NetworkId::Public
    }

    pub fn is_vfn_network(&self) -> bool {
        self == &NetworkId::Vfn
    }

    pub fn is_validator_network(&self) -> bool {
        self == &NetworkId::Validator
    }

    // /// Roles for a prioritization of relative upstreams
    // pub fn upstream_roles(&self, role: &RoleType) -> &'static [PeerRole] {
    //     match self {
    //         NetworkId::Validator => &[PeerRole::Validator],
    //         NetworkId::Public => &[
    //             PeerRole::PreferredUpstream,
    //             PeerRole::Upstream,
    //             PeerRole::ValidatorFullNode,
    //         ],
    //         NetworkId::Vfn => match role {
    //             RoleType::Validator => &[],
    //             RoleType::FullNode => &[PeerRole::Validator],
    //         },
    //     }
    // }

    // /// Roles for a prioritization of relative downstreams
    // pub fn downstream_roles(&self, role: &RoleType) -> &'static [PeerRole] {
    //     match self {
    //         NetworkId::Validator => &[PeerRole::Validator],
    //         // In order to allow fallbacks, we must allow for nodes to accept ValidatorFullNodes
    //         NetworkId::Public => &[
    //             PeerRole::ValidatorFullNode,
    //             PeerRole::Downstream,
    //             PeerRole::Known,
    //             PeerRole::Unknown,
    //         ],
    //         NetworkId::Vfn => match role {
    //             RoleType::Validator => &[PeerRole::ValidatorFullNode],
    //             RoleType::FullNode => &[],
    //         },
    //     }
    // }

    pub fn as_str(&self) -> &str {
        match self {
            NetworkId::Validator => "Validator",
            NetworkId::Public => "Public",
            NetworkId::Vfn => VFN_NETWORK,
        }
    }

    fn serialize_str<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.as_str().serialize(serializer)
    }
}

impl FromStr for NetworkId {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "validator" => Ok(NetworkId::Validator),
            "public" => Ok(NetworkId::Public),
            VFN_NETWORK => Ok(NetworkId::Vfn),
            _ => Err("Invalid network name"),
        }
    }
}

#[derive(Clone, Copy, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
/// Identifier of a node, represented as (network_id, peer_id)
pub struct PeerNetworkId {
    network_id: NetworkId,
    peer_id: PeerId,
}

impl PeerNetworkId {
    pub fn new(network_id: NetworkId, peer_id: PeerId) -> Self {
        Self {
            network_id,
            peer_id,
        }
    }

    pub fn network_id(&self) -> NetworkId {
        self.network_id
    }

    pub fn peer_id(&self) -> PeerId {
        self.peer_id
    }

    #[cfg(any(test, feature = "fuzzing"))]
    pub fn random() -> Self {
        Self::new(NetworkId::Public, PeerId::random())
    }

    #[cfg(any(test, feature = "fuzzing"))]
    pub fn random_validator() -> Self {
        Self::new(NetworkId::Validator, PeerId::random())
    }
}

impl fmt::Debug for PeerNetworkId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self)
    }
}

impl fmt::Display for PeerNetworkId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.network_id(), self.peer_id().short_str(),)
    }
}

/// Network type for consensus
#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum ConsensusMsg {
    /// DEPRECATED: Once this is introduced in the next release, please use
    /// [`ConsensusMsg::BlockRetrievalRequest`](ConsensusMsg::BlockRetrievalRequest) going forward
    /// This variant was renamed from `BlockRetrievalRequest` to `DeprecatedBlockRetrievalRequest`
    /// RPC to get a chain of block of the given length starting from the given block id.
    DeprecatedBlockRetrievalRequest(Box<BlockRetrievalRequestV1>),
    /// Carries the returned blocks and the retrieval status.
    BlockRetrievalResponse(Box<BlockRetrievalResponse>),
    /// Request to get a EpochChangeProof from current_epoch to target_epoch
    EpochRetrievalRequest(Box<EpochRetrievalRequest>),
    /// ProposalMsg contains the required information for the proposer election protocol to make
    /// its choice (typically depends on round and proposer info).
    ProposalMsg(Box<ProposalMsg>),
    /// This struct describes basic synchronization metadata.
    SyncInfo(Box<SyncInfo>),
    /// A vector of LedgerInfo with contiguous increasing epoch numbers to prove a sequence of
    /// epoch changes from the first LedgerInfo's epoch.
    EpochChangeProof(Box<EpochChangeProof>),
    /// VoteMsg is the struct that is ultimately sent by the voter in response for receiving a
    /// proposal.
    VoteMsg(Box<VoteMsg>),
    /// CommitProposal is the struct that is sent by the validator after execution to propose
    /// on the committed state hash root.
    CommitVoteMsg(Box<CommitVote>),
    /// CommitDecision is the struct that is sent by the validator after collecting no fewer
    /// than 2f + 1 signatures on the commit proposal. This part is not on the critical path, but
    /// it can save slow machines to quickly confirm the execution result.
    CommitDecisionMsg(Box<CommitDecision>),
    /// Quorum Store: Send a Batch of transactions.
    BatchMsg(Box<BatchMsg>),
    /// Quorum Store: Request the payloads of a completed batch.
    BatchRequestMsg(Box<BatchRequest>),
    /// Quorum Store: Response to the batch request.
    BatchResponse(Box<Batch>),
    /// Quorum Store: Send a signed batch digest. This is a vote for the batch and a promise that
    /// the batch of transactions was received and will be persisted until batch expiration.
    SignedBatchInfo(Box<SignedBatchInfoMsg>),
    /// Quorum Store: Broadcast a certified proof of store (a digest that received 2f+1 votes).
    ProofOfStoreMsg(Box<ProofOfStoreMsg>),
    /// Commit message
    CommitMessage(Box<CommitMessage>),
    /// Quorum Store: Response to the batch request.
    BatchResponseV2(Box<BatchResponse>),
    /// OrderVoteMsg is the struct that is broadcasted by a validator on receiving quorum certificate
    /// on a block.
    OrderVoteMsg(Box<OrderVoteMsg>),
    /// RoundTimeoutMsg is broadcasted by a validator once it decides to timeout the current round.
    RoundTimeoutMsg(Box<RoundTimeoutMsg>),
    /// RPC to get a chain of block of the given length starting from the given block id, using epoch and round.
    BlockRetrievalRequest(Box<BlockRetrievalRequest>),
}

/// Network type for consensus
impl ConsensusMsg {
    /// ConsensusMsg type in string
    /// TODO @bchocho @hariria can remove after all nodes upgrade to release with enum BlockRetrievalRequest (not struct)
    pub fn name(&self) -> &str {
        match self {
            ConsensusMsg::DeprecatedBlockRetrievalRequest(_) => "DeprecatedBlockRetrievalRequest",
            ConsensusMsg::BlockRetrievalResponse(_) => "BlockRetrievalResponse",
            ConsensusMsg::EpochRetrievalRequest(_) => "EpochRetrievalRequest",
            ConsensusMsg::ProposalMsg(_) => "ProposalMsg",
            ConsensusMsg::SyncInfo(_) => "SyncInfo",
            ConsensusMsg::EpochChangeProof(_) => "EpochChangeProof",
            ConsensusMsg::VoteMsg(_) => "VoteMsg",
            ConsensusMsg::OrderVoteMsg(_) => "OrderVoteMsg",
            ConsensusMsg::CommitVoteMsg(_) => "CommitVoteMsg",
            ConsensusMsg::CommitDecisionMsg(_) => "CommitDecisionMsg",
            ConsensusMsg::BatchMsg(_) => "BatchMsg",
            ConsensusMsg::BatchRequestMsg(_) => "BatchRequestMsg",
            ConsensusMsg::BatchResponse(_) => "BatchResponse",
            ConsensusMsg::SignedBatchInfo(_) => "SignedBatchInfo",
            ConsensusMsg::ProofOfStoreMsg(_) => "ProofOfStoreMsg",
            ConsensusMsg::CommitMessage(_) => "CommitMessage",
            ConsensusMsg::BatchResponseV2(_) => "BatchResponseV2",
            ConsensusMsg::RoundTimeoutMsg(_) => "RoundTimeoutV2",
            ConsensusMsg::BlockRetrievalRequest(_) => "BlockRetrievalRequest",
        }
    }
}

/// The interface from Consensus to Networking layer.
///
/// This is a thin wrapper around a `NetworkClient<ConsensusMsg>`, so it is easy
/// to clone and send off to a separate task. For example, the rpc requests
/// return Futures that encapsulate the whole flow, from sending the request to
/// remote, to finally receiving the response and deserializing. It therefore
/// makes the most sense to make the rpc call on a separate async task, which
/// requires the `ConsensusNetworkClient` to be `Clone` and `Send`.
#[derive(Clone)]
pub struct ConsensusNetworkClient<NetworkClient> {
    network_client: NetworkClient,
}

/// Supported protocols in preferred order (from highest priority to lowest).
pub const RPC: &[ProtocolId] = &[
    ProtocolId::ConsensusRpcCompressed,
    ProtocolId::ConsensusRpcBcs,
    ProtocolId::ConsensusRpcJson,
];

/// Supported protocols in preferred order (from highest priority to lowest).
pub const DIRECT_SEND: &[ProtocolId] = &[
    ProtocolId::ConsensusDirectSendCompressed,
    ProtocolId::ConsensusDirectSendBcs,
    ProtocolId::ConsensusDirectSendJson,
];

impl<NetworkClient: NetworkClientInterface<ConsensusMsg>> ConsensusNetworkClient<NetworkClient> {
    /// Returns a new consensus network client
    pub fn new(network_client: NetworkClient) -> Self {
        Self { network_client }
    }

    /// Send a single message to the destination peer
    pub fn send_to(&self, peer: PeerId, message: ConsensusMsg) -> Result<(), Error> {
        // let peer_network_id = self.get_peer_network_id_for_peer(peer);
        // self.network_client.send_to_peer(message, peer_network_id)
        todo!()
    }

    /// Send a single message to the destination peers
    pub fn send_to_many(&self, peers: Vec<PeerId>, message: ConsensusMsg) -> Result<(), Error> {
        // let peer_network_ids: Vec<PeerNetworkId> = peers
        //     .into_iter()
        //     .map(|peer| self.get_peer_network_id_for_peer(peer))
        //     .collect();
        // self.network_client.send_to_peers(message, peer_network_ids)
        todo!()
    }

    /// Send a RPC to the destination peer
    pub async fn send_rpc(
        &self,
        peer: PeerId,
        message: ConsensusMsg,
        rpc_timeout: Duration,
    ) -> Result<ConsensusMsg, Error> {
        // let peer_network_id = self.get_peer_network_id_for_peer(peer);
        // self.network_client
        //     .send_to_peer_rpc(message, rpc_timeout, peer_network_id)
        //     .await
        todo!()
    }

    pub async fn send_rpc_raw(
        &self,
        peer: PeerId,
        message: Bytes,
        rpc_timeout: Duration,
    ) -> Result<ConsensusMsg, Error> {
        // let peer_network_id = self.get_peer_network_id_for_peer(peer);
        // self.network_client
        //     .send_to_peer_rpc_raw(message, rpc_timeout, peer_network_id)
        //     .await
        todo!()
    }

    pub fn to_bytes_by_protocol(
        &self,
        peers: Vec<PeerId>,
        message: ConsensusMsg,
    ) -> anyhow::Result<HashMap<PeerId, Bytes>> {
        // let peer_network_ids: Vec<PeerNetworkId> = peers
        //     .into_iter()
        //     .map(|peer| self.get_peer_network_id_for_peer(peer))
        //     .collect();
        // Ok(self
        //     .network_client
        //     .to_bytes_by_protocol(peer_network_ids, message)?
        //     .into_iter()
        //     .map(|(peer_network_id, bytes)| (peer_network_id.peer_id(), bytes))
        //     .collect())
        todo!()
    }

    // TODO: we shouldn't need to expose this. Migrate the code to handle
    // peer and network ids.
    fn get_peer_network_id_for_peer(&self, peer: PeerId) -> PeerNetworkId {
        PeerNetworkId::new(NetworkId::Validator, peer)
    }

    pub fn sort_peers_by_latency(&self, peers: &mut [PeerId]) {
        // self.network_client
        //     .sort_peers_by_latency(NetworkId::Validator, peers);
        todo!()
    }
}
