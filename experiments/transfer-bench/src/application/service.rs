//! Composes application command execution with the injected lifecycle store.
use super::commands::Request;
use crate::{Result, config::EngineConfig, infrastructure::transfer_store::SqliteTransferStore};
use sendnear_application::TransferService;
use sendnear_domain::transfer::{TransferId, TransferState};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

pub(crate) fn envelope(result: Result<Value>) -> String {
    match result {
        Ok(data) => json!({"ok":true,"data":data}).to_string(),
        Err(e) => json!({"ok":false,"error":e.to_string()}).to_string(),
    }
}

pub(crate) fn request(root: &Path, raw: &str) -> String {
    let result = (|| -> Result<Value> {
        if root.as_os_str().len() > crate::config::MAX_ROOT_BYTES
            || !root.is_absolute()
            || !root.is_dir()
        {
            return Err("invalid application directory".into());
        }
        #[cfg(any(windows,target_os="android"))]
        if let Some(result)=super::granular_bridge::dispatch(root,raw){return Ok(json!({"ok":true,"data":result?}));}
        let req = Request::parse(raw)?;
        if let Some(result) = req.local_control(root) {
            return Ok(json!({"ok":true,"data":result?}));
        }
        if let Some(limit) = req.history_limit() {
            return Ok(
                json!({"ok":true,"data":crate::infrastructure::transfer_store::history(root,limit)?}),
            );
        }
        if req.queue_recover() {
            let lease =
                SqliteTransferStore::open(root).map_err(|_| "Transfer journal unavailable")?;
            return Ok(
                json!({"ok":true,"data":crate::infrastructure::queue_store::recover(root,|id|lease.state_for(id))?}),
            );
        }
        if let Some(result) = req.batch_admin(root) {
            return Ok(json!({"ok":true,"data":result?}));
        }
        let batch = req.batch_dispatch()?;
        let queued = req.queue_run()?;
        let config = EngineConfig::load()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(config.workers)
            .enable_all()
            .build()?;
        runtime.block_on(async {
            if let Some((requests,mixed))=req.parallel_requests(){return Ok(json!({"ok":true,"data":super::parallel::run(root,requests,mixed,config.stream_kib_per_second).await?}));}
            let (req,batch_id)=match batch{Some((id,request))=>(request,Some(id)),None=>(req,None)};
            let (req,job)=match queued{
                Some((id,request,intent))=>(request,Some((id,intent))),
                None=>(req,None),
            };
            if let Some(direction)=req.direction() {
                let id=match &job{
                    Some((id,_))=>id.clone(),
                    None=>TransferId::parse(&crate::app_session::nonce()?).ok_or("Invalid generated id")?,
                };
                let v=req.value();
                let binding=if v["op"]=="offer_send"{
                    let cert=crate::offer::cert(v["card"].as_str().ok_or("Missing device card")?)?;
                    Some(crate::progress::OfferBinding{session:v["session"].as_str().ok_or("Missing session")?.to_owned(),peer:crate::app_session::fingerprint(&cert)})
                } else {None};
                let _guard=crate::progress::CancelGuard::acquire(root,id.clone(),direction,binding)?;
                _guard.configure_stream(config.stream_kib_per_second)?;
                let mut store=SqliteTransferStore::open(root).map_err(|_|"Transfer journal unavailable")?;
                let recovery=req.recovery_id();
                if let Some(recovery)=&recovery{
                    if let Some(batch_id)=batch_id{
                        store.bind_batch(crate::infrastructure::transfer_store::batch::binding(root,batch_id,recovery.clone(),v)?);
                    }
                    store.bind_recovery(recovery.clone());_guard.enable_pause(recovery.clone())?;
                }
                if let Some((_,intent))=&job{crate::infrastructure::queue_store::claim(root,&id,intent)?;}
                let mut service=TransferService::new(store);
                let outcome=service.run(&id,direction, || crate::progress::scope(id.clone(),async {
                    let result=tokio::select! {
                        biased;
                        result=crate::app_session::execute(root,req.value())=>result,
                        reason=crate::progress::cancelled()=>Err(reason.into()),
                    };
                    let v=req.value();
                    if result.is_err() && v["op"]=="offer_send" && v["direct"]==true
                        && let (Some(card),Some(addr),Some(session))=(v["card"].as_str(),v["address"].as_str(),v["session"].as_str())
                        && let Ok(cert)=crate::offer::cert(card) {
                        // Best effort remote cleanup; expiry still bounds an unreachable mailbox.
                        let _=tokio::time::timeout(Duration::from_millis(800),crate::control::call(root,cert,addr,&json!({"op":"withdraw","session":session}))).await;
                    }
                    result
                }), |error| match error.to_string().as_str(){"Transfer cancelled"=>TransferState::Cancelled,"Transfer paused"=>TransferState::Paused,_=>TransferState::Failed})
                    .await;
                let outcome=match outcome{
                    Ok(outcome)=>outcome,
                    Err(error)=>{
                        if job.is_some(){let _=crate::infrastructure::queue_store::finish(root,&id,TransferState::Failed);}
                        return Err(error);
                    }
                };
                let state=match &outcome.operation{
                    Ok(_)=>TransferState::Completed,
                    Err(e) if e.to_string()=="Transfer cancelled"=>TransferState::Cancelled,
                    Err(e) if e.to_string()=="Transfer paused"=>TransferState::Paused,
                    Err(_)=>TransferState::Failed,
                };
                let queue_warning=job.is_some() && crate::infrastructure::queue_store::finish(root,&id,state).is_err();
                let warning=outcome.persistence_error.is_some() || queue_warning;
                match outcome.operation.map(|mut data| {data["transfer_id"]=json!(id.as_str());data}) {
                    Ok(data) => Ok(if warning {json!({"ok":true,"data":data,"warning":"Transfer completed; lifecycle record could not be finalized"})} else {json!({"ok":true,"data":data})}),
                    Err(error) if state==TransferState::Paused && !warning => Ok(json!({"ok":false,"error":error.to_string(),"state":"paused","transfer_id":id.as_str(),"recovery_id":recovery.as_ref().map(TransferId::as_str)})),
                    Err(error) => Ok(if warning {json!({"ok":false,"error":error.to_string(),"warning":"Transfer lifecycle record could not be finalized"})} else {json!({"ok":false,"error":error.to_string()})}),
                }
            } else {
                Ok(json!({"ok":true,"data":crate::app_session::execute(root,req.value()).await?}))
            }
        })
    })();
    match result {
        Ok(v) => v.to_string(),
        Err(e) => json!({"ok":false,"error":e.to_string()}).to_string(),
    }
}
