//! Application orchestration, with explicitly injected persistence and execution.
use sendnear_domain::transfer::{Direction, TransferId, TransferState};
use std::future::Future;

pub trait TransferStore {
    type Error;
    fn begin(&mut self, id: &TransferId, direction: Direction) -> Result<(), Self::Error>;
    fn finish(&mut self, state: TransferState) -> Result<(), Self::Error>;
}

pub struct RunOutcome<T, E, S> {
    pub operation: Result<T, E>,
    pub persistence_error: Option<S>,
}

pub struct TransferService<S> {
    store: S,
}

impl<S: TransferStore> TransferService<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    pub async fn run<T, E, F: Future<Output = Result<T, E>>>(
        &mut self,
        id: &TransferId,
        direction: Direction,
        operation: impl FnOnce() -> F,
        classify: impl FnOnce(&E) -> TransferState,
    ) -> Result<RunOutcome<T, E, S::Error>, S::Error> {
        self.store.begin(id, direction)?;
        let result = operation().await;
        let state = match &result {
            Ok(_) => TransferState::Completed,
            Err(error) => classify(error),
        };
        let persistence_error = self.store.finish(state).err();
        Ok(RunOutcome {
            operation: result,
            persistence_error,
        })
    }
}

pub mod granular;
