//! Atomic native intent and claim coordinator. OS I/O is outside transactions.
use super::*;
use harness_application::native_journal::*;
use serde_json::{json, Value};
mod continuation;
mod metering;
mod observations;
mod queries;
mod receipt;
use continuation::*;
pub(super) use observations::assert_native_terminal;
use observations::observe;
use queries::*;

impl NativeDispatchJournal for SqliteStore {
    fn prepare_native(
        &self,
        principal: &AuthenticatedPrincipal,
        intent: NativeIntent,
    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>> {
        let principal = principal.clone();
        self.perform(move |c|{
            if let Some(model)=&intent.model {label(model,255)?;}
            label(&intent.operation_id,255)?;label(&intent.binding.engine_version,255)?;label(&intent.binding.auth_profile,255)?;label(&intent.binding.workspace_id,4096)?;
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            let run=run_view(&tx,intent.owner.run_id())?;
            let policy=current_policy(&tx,run.scope.project_id())?;
            if policy.owner!=*principal.id() || policy.digest!=intent.binding.policy_digest || intent.binding.project_id!=*run.scope.project_id() {return Err(StoreError::AuthorizationChanged);}
            if run.revision!=intent.owner.revision() || run.fence!=intent.owner.fence(){return Err(StoreError::Conflict);}
            let (attempt,verification,boundary,metering)=match &intent.owner {
                NativeOwner::Builder(lease)=>{
                    assert_lease(&tx,lease,PersistedRunState::Running)?;
                    if intent.binding.role!=harness_domain::policy::Role::Builder || !policy.allowed_engines.contains(&intent.binding.engine_id){return Err(StoreError::AuthorizationChanged);}
                    let (engine,boundary,authorization):(String,String,String)=tx.query_row("SELECT a.engine_id,z.boundary,z.policy_digest FROM attempts a JOIN attempt_authorizations z ON z.attempt_id=a.attempt_id WHERE a.attempt_id=?1",[lease.scope().attempt_id().as_str()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db)?;
                    if engine!=intent.binding.engine_id.as_str() || authorization!=policy.digest.as_str(){return Err(StoreError::AuthorizationChanged);}
                    let metering=match intent.metering {
                        NativeMetering::UnmeteredFixture if intent.profile=="controlled-fixture" && engine=="native-fixture" && boundary=="user_process"=>"fixture",
                        NativeMetering::ProviderTokens if intent.profile=="restricted-sandbox" && boundary=="verified_sandbox"=>"provider",
                        _=>return Err(invalid("native builder profile and metering mismatch")),
                    };
                    (Some(lease.scope().attempt_id().as_str()),None,boundary,metering)
                },
                NativeOwner::Verification(lease)=>{
                    if intent.binding.engine_id.as_str()!="native-checker" || intent.metering!=NativeMetering::UnmeteredChecker || intent.binding.role!=harness_domain::policy::Role::Evaluator {return Err(invalid("independent checker profile mismatch"));}
                    let boundary=match intent.profile.as_str(){"native-checker-controlled"=>"user_process","native-checker-isolated"=>"verified_sandbox",_=>return Err(invalid("unknown native checker profile"))};
                    if run.current_candidate.as_ref()!=Some(lease.candidate_id()) || run.state!=PersistedRunState::AwaitingVerification{return Err(StoreError::Conflict);}
                    (None,Some(lease.id().as_str()),boundary.to_owned(),"checker")
                }
            };
            if policy.require_sandbox && boundary!="verified_sandbox"{return Err(StoreError::AuthorizationChanged);}
            tx.execute("INSERT INTO native_operations(operation_id,run_id,attempt_id,verification_id,role,revision,fence,principal,policy_digest,request_digest,workspace_digest,binding_json,profile,boundary,metering) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",params![intent.operation_id,intent.owner.run_id().as_str(),attempt,verification,intent.owner.role(),number(intent.owner.revision())?,number(intent.owner.fence())?,principal.id().as_str(),policy.digest.as_str(),intent.request_digest.as_str(),intent.workspace_digest.as_str(),{let mut value=binding_value(&intent.binding);value["model"]=json!(intent.model);value.to_string()},intent.profile,boundary,metering]).map_err(db)?;
            append_event(&tx,intent.owner.run_id(),"native_prepared",json!({"operation_id":intent.operation_id,"role":intent.owner.role(),"request_digest":intent.request_digest.as_str()}))?;
            let result=read_operation(&tx,&intent.operation_id)?;tx.commit().map_err(db)?;Ok(result)
        })
    }
    fn claim_native(
        &self,
        principal: &AuthenticatedPrincipal,
        operation_id: &str,
    ) -> BoxFuture<'_, Result<NativeClaimRecord, StoreError>> {
        let p = principal.clone();
        let id = operation_id.to_owned();
        self.perform(move |c|{
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            let n=read_operation(&tx,&id)?;authority(&tx,&p,&n)?;
            if n.state!=NativeState::Prepared{return Err(StoreError::Conflict);}
            let b=stored_binding(&tx,&id)?;
            if n.role=="builder" {
                tx.execute("INSERT INTO dispatch_claims(attempt_id,engine_id,auth_profile,workspace_id,engine_version,role,policy_digest) VALUES(?1,?2,?3,?4,?5,'builder',?6)",params![n.owner_id,text(&b,"engine")?,text(&b,"auth_profile")?,text(&b,"workspace")?,text(&b,"engine_version")?,n.policy_digest.as_str()]).map_err(db)?;
            } else {
                tx.execute(super::queries::CLAIM_VERIFICATION,params![n.owner_id,number(n.revision)?,number(n.fence)?,p.id().as_str(),n.policy_digest.as_str()]).map_err(db)?;
            }
            require_one(tx.execute("UPDATE native_operations SET state='claimed' WHERE operation_id=?1 AND state='prepared'",[&id]).map_err(db)?)?;
            append_event(&tx,&n.run_id,"native_claimed",json!({"operation_id":id,"revision":n.revision,"fence":n.fence}))?;
            let permit=NativeClaimRecord{operation_id:id.clone(),run_id:n.run_id,revision:n.revision,fence:n.fence,request_digest:n.request_digest,boundary:boundary(&tx,&id)?};
            tx.commit().map_err(db)?;Ok(permit)
        })
    }
}

impl NativeOperationReader for SqliteStore {
    fn load_native(
        &self,
        operation_id: &str,
    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>> {
        let id = operation_id.to_owned();
        self.perform(move |c| read_operation(c, &id))
    }
    fn list_native(
        &self,
        run: &RunId,
    ) -> BoxFuture<'_, Result<Vec<NativeOperationView>, StoreError>> {
        let run = run.clone();
        self.perform(move|c|{let tx=c.transaction().map_err(db)?;let ids:Vec<String>={let mut s=tx.prepare("SELECT operation_id FROM native_operations WHERE run_id=?1 ORDER BY operation_id").map_err(db)?;let rows=s.query_map([run.as_str()],|r|r.get(0)).map_err(db)?;rows.collect::<Result<Vec<_>,_>>().map_err(db)?};let result=ids.iter().map(|id|read_operation(&tx,id)).collect::<Result<_,_>>()?;tx.commit().map_err(db)?;Ok(result)})
    }
}

impl NativeObservationWriter for SqliteStore {
    fn observe_native(
        &self,
        principal: &AuthenticatedPrincipal,
        operation_id: &str,
        observation: NativeObservation,
    ) -> BoxFuture<'_, Result<NativeOperationView, StoreError>> {
        let p = principal.clone();
        let id = operation_id.to_owned();
        self.perform(move |c| observe(c, &p, &id, observation))
    }
}

impl ContinuationStore for SqliteStore {
    fn issue_continuation(
        &self,
        principal: &AuthenticatedPrincipal,
        request: ContinuationGrantRequest,
        now_unix_ms: u64,
    ) -> BoxFuture<'_, Result<(), StoreError>> {
        let p = principal.clone();
        self.perform(move|c|{
            label(&request.grant_id,255)?;validate_continuation(&request.binding)?;
            if request.expires_at_unix_ms<=now_unix_ms || request.expires_at_unix_ms-now_unix_ms>86_400_000{return Err(invalid("continuation expiry must be within 24 hours"));}
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;let n=read_operation(&tx,&request.operation_id)?;authority(&tx,&p,&n)?;
            check_continuation(&tx,&n,&request.binding)?;
            tx.execute("INSERT INTO native_continuations(grant_id,operation_id,binding_json,expires_at) VALUES(?1,?2,?3,?4)",params![request.grant_id,request.operation_id,continuation_json(&request.binding).to_string(),number(request.expires_at_unix_ms)?]).map_err(db)?;
            append_event(&tx,&n.run_id,"native_continuation_issued",json!({"grant_id":request.grant_id,"operation_id":request.operation_id}))?;tx.commit().map_err(db)
        })
    }
    fn claim_continuation(
        &self,
        principal: &AuthenticatedPrincipal,
        grant_id: &str,
        expected: ContinuationBinding,
        now_unix_ms: u64,
    ) -> BoxFuture<'_, Result<ClaimedContinuation, StoreError>> {
        let p = principal.clone();
        let id = grant_id.to_owned();
        self.perform(move|c|{
            validate_continuation(&expected)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            let (op,binding,expiry,claimed):(String,String,i64,Option<i64>)=tx.query_row("SELECT operation_id,binding_json,expires_at,claimed_at FROM native_continuations WHERE grant_id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?.ok_or(StoreError::NotFound)?;
            if claimed.is_some() || now_unix_ms>=natural(expiry)? || serde_json::from_str::<Value>(&binding).map_err(invalid)?!=continuation_json(&expected){return Err(StoreError::Conflict);}
            let n=read_operation(&tx,&op)?;authority(&tx,&p,&n)?;check_continuation(&tx,&n,&expected)?;
            require_one(tx.execute("UPDATE native_continuations SET claimed_at=?2 WHERE grant_id=?1 AND claimed_at IS NULL",params![id,number(now_unix_ms)?]).map_err(db)?)?;
            append_event(&tx,&n.run_id,"native_continuation_claimed",json!({"grant_id":id,"operation_id":op}))?;tx.commit().map_err(db)?;
            Ok(ClaimedContinuation{grant_id:id,operation_id:op,binding:expected})
        })
    }
}

impl SqliteStore {
    /// Complete owner identity history in one committed snapshot. The caller
    /// still validates its lease against RunView and claims through the journal.
    pub async fn load_native_histories(
        &self,
        run: &RunId,
    ) -> Result<(Vec<AttemptId>, Vec<VerificationId>), StoreError> {
        let run = run.clone();
        self.perform(move|c|{
            let tx=c.transaction().map_err(db)?;
            run_view(&tx,&run)?;
            let attempts={let mut s=tx.prepare("SELECT attempt_id FROM attempts WHERE run_id=?1 ORDER BY fence,attempt_id").map_err(db)?;let rows=s.query_map([run.as_str()],|r|r.get::<_,String>(0)).map_err(db)?;rows.map(|r|AttemptId::new(r.map_err(db)?).map_err(invalid)).collect::<Result<Vec<_>,_>>()?};
            let verifications={let mut s=tx.prepare("SELECT verification_id FROM verification_runs WHERE run_id=?1 ORDER BY verification_id").map_err(db)?;let rows=s.query_map([run.as_str()],|r|r.get::<_,String>(0)).map_err(db)?;rows.map(|r|VerificationId::new(r.map_err(db)?).map_err(invalid)).collect::<Result<Vec<_>,_>>()?};
            tx.commit().map_err(db)?;Ok((attempts,verifications))
        }).await
    }
}
