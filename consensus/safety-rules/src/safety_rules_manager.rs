// Copyright © Aptos Foundation
// Parts of the project are originally copyright © Meta Platforms, Inc.
// SPDX-License-Identifier: Apache-2.0

use crate::{
    local_client::LocalClient,
    persistent_safety_storage::PersistentSafetyStorage,
    process::ProcessService,
    remote_service::RemoteService,
    serializer::{SerializerClient, SerializerService},
    thread::ThreadService,
    SafetyRules, TSafetyRules,
};
use aptos_infallible::RwLock;
use aptos_secure_storage::{KVStorage, Storage};
use std::{sync::Arc, time::Instant};
use crate::secure_backend_config::SecureBackend;

pub fn storage(backend: &SecureBackend) -> PersistentSafetyStorage {
    let internal_storage: Storage = backend.into();
    if let Err(error) = internal_storage.available() {
        panic!("Storage is not available: {:?}", error);
    }

    let storage =
        PersistentSafetyStorage::new(internal_storage, false);

    // let mut storage = if storage.author().is_ok() {
    //     storage
    // } else if !matches!(
    //         config.initial_safety_rules_config,
    //         InitialSafetyRulesConfig::None
    //     ) {
    //     let identity_blob = config
    //         .initial_safety_rules_config
    //         .identity_blob()
    //         .expect("No identity blob in initial safety rules config");
    //     let waypoint = config.initial_safety_rules_config.waypoint();
    //
    //     let backend = &config.backend;
    //     let internal_storage: Storage = backend.into();
    //     PersistentSafetyStorage::initialize(
    //         internal_storage,
    //         identity_blob
    //             .account_address
    //             .expect("AccountAddress needed for safety rules"),
    //         identity_blob
    //             .consensus_private_key
    //             .expect("Consensus key needed for safety rules"),
    //         waypoint,
    //         config.enable_cached_safety_data,
    //     )
    // } else {
    //     panic!(
    //         "Safety rules storage is not initialized, provide an initial safety rules config"
    //     )
    // };
    //
    // // Ensuring all the overriding consensus keys are in the storage.
    // let timer = Instant::now();
    // for blob in config
    //     .initial_safety_rules_config
    //     .overriding_identity_blobs()
    //     .unwrap_or_default()
    // {
    //     if let Some(sk) = blob.consensus_private_key {
    //         let pk_hex = hex::encode(PublicKey::from(&sk).to_bytes());
    //         let storage_key = format!("{}_{}", CONSENSUS_KEY, pk_hex);
    //         match storage.internal_store().set(storage_key.as_str(), sk) {
    //             Ok(_) => {
    //                 info!("Setting {storage_key} succeeded.");
    //             },
    //             Err(e) => {
    //                 warn!("Setting {storage_key} failed with internal store set error: {e}");
    //             },
    //         }
    //     }
    // }
    // info!("Overriding key work time: {:?}", timer.elapsed());

    storage
}

enum SafetyRulesWrapper {
    Local(Arc<RwLock<SafetyRules>>),
    Process(ProcessService),
    Serializer(Arc<RwLock<SerializerService>>),
    Thread(ThreadService),
}

pub struct SafetyRulesManager {
    internal_safety_rules: SafetyRulesWrapper,
}

impl SafetyRulesManager {
    pub fn new(backend: &SecureBackend) -> Self {
        let storage = storage(backend);
        Self::new_local(storage)
    }

    pub fn new_local(storage: PersistentSafetyStorage) -> Self {
        let safety_rules = SafetyRules::new(storage, true);
        Self {
            internal_safety_rules: SafetyRulesWrapper::Local(Arc::new(RwLock::new(safety_rules))),
        }
    }

    pub fn client(&self) -> Box<dyn TSafetyRules + Send + Sync> {
        match &self.internal_safety_rules {
            SafetyRulesWrapper::Local(safety_rules) => {
                Box::new(LocalClient::new(safety_rules.clone()))
            },
            SafetyRulesWrapper::Process(process) => Box::new(process.client()),
            SafetyRulesWrapper::Serializer(serializer_service) => {
                Box::new(SerializerClient::new(serializer_service.clone()))
            },
            SafetyRulesWrapper::Thread(thread) => Box::new(thread.client()),
        }
    }
}
