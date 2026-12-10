//! Bounded direct sends, or one explicit incoming approval plus one outgoing send.
use super::commands::Request;
use crate::{
    Result,
    infrastructure::transfer_store::SqliteTransferStore,
    progress::{self, CancelGuard, OfferBinding},
};
use sendnear_domain::transfer::{Direction, TransferId, TransferState};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

struct Job {
    id: TransferId,
    request: Request,
    binding: OfferBinding,
    direction: Direction,
}

fn job(raw: &str) -> Result<Job> {
    let request = Request::parse(raw)?;
    let _ = request.queue_intent()?; // same durable local source and certificate policy
    let v = request.value();
    if v["direct"] != true {
        return Err("Parallel sends require direct offers".into());
    }
    let cert = crate::offer::cert(v["card"].as_str().ok_or("Missing device card")?)?;
    let binding = OfferBinding {
        peer: crate::app_session::fingerprint(&cert),
        session: v["session"].as_str().ok_or("Missing session")?.to_owned(),
    };
    let id = TransferId::parse(&crate::app_session::nonce()?).ok_or("Invalid generated id")?;
    Ok(Job {
        id,
        request,
        binding,
        direction: Direction::Send,
    })
}

fn receive_job(raw: &str, own: &str) -> Result<Job> {
    let request = Request::parse(raw)?;
    let v = request.value();
    if v["op"] != "offer_accept"
        || v["offer"]["direct"] != true
        || v["offer"]["mode"] != "connect"
        || v["quick"] == true
        || v["qr_auto"] == true
        || !v["receive_dir"].is_null()
    {
        return Err("Mixed transfer requires manual approval of a direct connect-mode offer into the default inbox".into());
    }
    let offer = &v["offer"];
    let cert = crate::offer::cert(offer["card"].as_str().ok_or("Missing sender card")?)?;
    let peer = crate::app_session::fingerprint(&cert);
    let session = offer["session"]
        .as_str()
        .ok_or("Missing session")?
        .to_owned();
    if offer["sender"] != peer
        || offer["target"] != own
        || offer["code"] != crate::offer::code(&peer, own, &session)?
    {
        return Err("Offer identity mismatch".into());
    }
    // Exact authenticated pending mailbox entry; actual approve() claims it
    // atomically again. Never authorize from a caller-constructed offer alone.
    if !crate::control::incoming(own)?.iter().any(|o| o == offer) {
        return Err("No matching authenticated pending offer".into());
    }
    let id = TransferId::parse(&crate::app_session::nonce()?).ok_or("Invalid generated id")?;
    Ok(Job {
        id,
        request,
        binding: OfferBinding { session, peer },
        direction: Direction::Receive,
    })
}

async fn execute(root: &Path, job: &Job) -> Result<Value> {
    let v = job.request.value();
    let result = tokio::select! {
        biased;
        reason=progress::cancelled()=>Err(reason.into()),
        result=crate::app_session::execute(root,v)=>result,
    };
    if job.direction == Direction::Send
        && result.is_err()
        && let (Some(card), Some(addr), Some(session)) = (
            v["card"].as_str(),
            v["address"].as_str(),
            v["session"].as_str(),
        )
        && let Ok(cert) = crate::offer::cert(card)
    {
        let _ = tokio::time::timeout(
            Duration::from_millis(800),
            crate::control::call(
                root,
                cert,
                addr,
                &json!({"op":"withdraw","session":session}),
            ),
        )
        .await;
    }
    result
}
async fn run_one(
    root: &Path,
    job: Job,
    guard: CancelGuard,
    store: &std::sync::Mutex<SqliteTransferStore>,
) -> Value {
    let result = progress::scope(job.id.clone(), execute(root, &job)).await;
    let state = match &result {
        Ok(_) => TransferState::Completed,
        Err(e) if e.to_string() == "Transfer cancelled" => TransferState::Cancelled,
        Err(_) => TransferState::Failed,
    };
    let persisted = store
        .lock()
        .ok()
        .is_some_and(|mut s| s.finish_parallel(&job.id, state).is_ok());
    drop(guard);
    let mut response = match result {
        Ok(data) => {
            json!({"id":job.id.as_str(),"direction":job.direction.as_str(),"state":state.as_str(),"data":data})
        }
        Err(e) => {
            json!({"id":job.id.as_str(),"direction":job.direction.as_str(),"state":state.as_str(),"error":e.to_string()})
        }
    };
    if !persisted {
        response["warning"] =
            json!("Lifecycle outcome could not be persisted; do not retry blindly");
    }
    response
}

pub(crate) async fn run(
    root: &Path,
    requests: &[String],
    mixed: bool,
    stream_rate: usize,
) -> Result<Value> {
    if !cfg!(any(windows, target_os = "android")) || (mixed && !cfg!(windows)) {
        return Err("This parallel transfer mode is unavailable on this platform".into());
    }
    let [first, second] = requests else {
        return Err("Exactly two transfer requests required".into());
    };
    let a = job(first)?;
    // Initialize before polling the paired futures.
    let (own, _) = crate::app_session::identity(root)?;
    let own = crate::app_session::fingerprint(&own);
    let b = if mixed {
        receive_job(second, &own)?
    } else {
        job(second)?
    };
    #[cfg(target_os = "android")]
    let _snapshot = {
        let first = &a.request.value()["files"];
        let second = &b.request.value()["files"];
        let files = first
            .as_array()
            .ok_or("Private single-file snapshot required")?;
        if first != second || files.len() != 1 {
            return Err(
                "Android parallel send requires the same private single-file selection".into(),
            );
        }
        let path = Path::new(
            files[0]["path"]
                .as_str()
                .ok_or("Missing private snapshot")?,
        );
        crate::app_session::checkpoint::source(root, path)?
    };
    if a.binding.peer == b.binding.peer || a.binding.session == b.binding.session {
        return Err("Parallel transfers require distinct peers and sessions".into());
    }
    if a.binding.peer == own || b.binding.peer == own {
        return Err("Cannot transfer to own identity".into());
    }
    let mut store = SqliteTransferStore::open(root).map_err(|_| "Transfer journal unavailable")?;
    let (ga, gb) = CancelGuard::acquire_pair(
        root,
        [
            (a.id.clone(), a.binding.clone(), a.direction),
            (b.id.clone(), b.binding.clone(), b.direction),
        ],
    )?;
    ga.configure_stream(stream_rate)?;
    gb.configure_stream(stream_rate)?;
    store.begin_parallel([(&a.id, a.direction), (&b.id, b.direction)])?;
    let store = std::sync::Mutex::new(store);
    let (a, b) = tokio::join!(run_one(root, a, ga, &store), run_one(root, b, gb, &store));
    Ok(json!({"transfers":[a,b]}))
}
