//! Shared application use cases for native and web hosts.
//!
//! The runtime surface is deliberately small in PR-01. Both hosts call the
//! same service methods; host adapters only translate transport details.

use runtime_contracts::{
    CONTRACT_VERSION, HealthResponse, HostKind, RuntimePort, RuntimeResponse, SERVICE_NAME,
};

mod source;
mod split;
mod wizard;

pub use source::{
    IngestedSource, InputFile, InputFileError, InputFilePort, InputFileRequest, InputOrigin,
    NativeInputFilePort, OwnedBytesInputFilePort, SourceIngestionError, SourceIngestionService,
};
pub use split::{SavedSplit, SplitService, SplitServiceError};
pub use wizard::{
    CreatedProject, FIRST_STEP, LAST_STEP, MAX_CONCURRENCY, MAX_TARGET_CHARACTERS, MIN_CONCURRENCY,
    MIN_TARGET_CHARACTERS, ProjectWizardError, ProjectWizardService, WizardValidation,
};

use renovel_storage::Storage;
use std::sync::Arc;

#[derive(Clone)]
pub struct RuntimeService {
    host: HostKind,
    source_ingestion: Option<SourceIngestionService>,
    splitter: Option<SplitService>,
    wizard: Option<ProjectWizardService>,
}

impl RuntimeService {
    pub const fn new(host: HostKind) -> Self {
        Self {
            host,
            source_ingestion: None,
            splitter: None,
            wizard: None,
        }
    }

    pub fn with_storage(host: HostKind, storage: Arc<Storage>) -> Self {
        Self {
            host,
            source_ingestion: Some(SourceIngestionService::new(Arc::clone(&storage))),
            splitter: Some(SplitService::new(Arc::clone(&storage))),
            wizard: Some(ProjectWizardService::new(storage)),
        }
    }

    pub const fn host(&self) -> HostKind {
        self.host
    }

    pub fn source_ingestion(&self) -> Option<&SourceIngestionService> {
        self.source_ingestion.as_ref()
    }

    pub fn splitter(&self) -> Option<&SplitService> {
        self.splitter.as_ref()
    }

    pub fn wizard(&self) -> Option<&ProjectWizardService> {
        self.wizard.as_ref()
    }

    fn capabilities(&self) -> Vec<String> {
        let mut capabilities = vec!["runtime.health".to_owned(), "runtime.info".to_owned()];
        if self.source_ingestion.is_some() {
            capabilities.push("source.ingest".to_owned());
        }
        if self.splitter.is_some() {
            capabilities.push("split.preview".to_owned());
            capabilities.push("split.save".to_owned());
        }
        if self.wizard.is_some() {
            capabilities.push("project.wizard".to_owned());
            capabilities.push("project.snapshot".to_owned());
        }
        capabilities
    }
}

impl RuntimePort for RuntimeService {
    fn health(&self) -> HealthResponse {
        HealthResponse {
            status: "ok".to_owned(),
            service: SERVICE_NAME.to_owned(),
            contract_version: CONTRACT_VERSION.to_owned(),
            host: self.host,
        }
    }

    fn runtime(&self) -> RuntimeResponse {
        RuntimeResponse {
            contract_version: CONTRACT_VERSION.to_owned(),
            service: SERVICE_NAME.to_owned(),
            host: self.host,
            mode: self.host.mode().to_owned(),
            capabilities: self.capabilities(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_and_web_hosts_share_the_same_use_case_contract() {
        let native = RuntimeService::new(HostKind::Native);
        let web = RuntimeService::new(HostKind::Web);

        assert_eq!(native.health().status, web.health().status);
        assert_eq!(
            native.runtime().contract_version,
            web.runtime().contract_version
        );
        assert_eq!(native.runtime().capabilities, web.runtime().capabilities);
        assert_eq!(native.host(), HostKind::Native);
        assert_eq!(web.host(), HostKind::Web);
    }
}
