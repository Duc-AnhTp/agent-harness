//! Policy head lookup and authorized local bootstrap, separate from workflow state.
use super::{
    db,
    invalid,
    number,
    parse_policy,
    BoxFuture,
    PolicyConfiguration,
    ProjectId,
    ProjectPolicy,
    PolicyRepository,
    SqliteStore,
    StoreError,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

impl SqliteStore {
    /// Administrative bootstrap, not exposed by the public command DTO. Policy
    /// version changes are append-only and invalidate already-issued grants.
    pub async fn install_policy(
        &self,
        configuration: PolicyConfiguration,
    ) -> Result<ProjectPolicy, StoreError> {
        let (policy, bytes) = configuration.into_record()?;
        self.perform(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db)?;
            tx.execute("INSERT INTO projects(project_id) VALUES(?1) ON CONFLICT DO NOTHING",[policy.project_id.as_str()]).map_err(db)?;
            let revision = number(policy.revision)?;
            let old:Option<i64>=tx.query_row("SELECT p.revision FROM policies p JOIN project_policy_heads h ON \
                h.policy_digest=p.policy_digest WHERE h.project_id=?1",[policy.project_id.as_str()],|r|r.get(0)).optional().map_err(db)?;
            if old.is_some_and(|v|v>=revision) {return Err(StoreError::Conflict);}
            tx.execute("INSERT INTO policies(policy_digest,project_id,revision,document_json) VALUES(?1,?2,?3,?4)",params![policy.digest.as_str(),policy.project_id.as_str(),number(policy.revision)?,String::from_utf8(bytes).map_err(invalid)?]).map_err(db)?;
            tx.execute("INSERT INTO project_policy_heads(project_id,policy_digest) VALUES(?1,?2) ON \
                CONFLICT(project_id) DO UPDATE SET policy_digest=excluded.policy_digest",params![policy.project_id.as_str(),policy.digest.as_str()]).map_err(db)?;
            tx.commit().map_err(db)?;Ok(policy)
        }).await
    }
}

pub(super) fn current_policy(
    connection: &Connection,
    project: &ProjectId,
) -> Result<ProjectPolicy, StoreError> {
    // Cache only compiled SQL on this connection. Each call binds its scope,
    // reads the current transaction snapshot and revalidates the policy bytes.
    let row:Option<(String,String)>=connection.prepare_cached("SELECT p.document_json,p.policy_digest FROM policies p JOIN project_policy_heads h ON \
                h.policy_digest=p.policy_digest WHERE h.project_id=?1").map_err(db)?.query_row([project.as_str()],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
    let (document, digest) = row.ok_or(StoreError::NotFound)?;
    let policy = parse_policy(document.as_bytes())?;
    if policy.digest.as_str() != digest || policy.project_id != *project {
        return Err(invalid("stored policy failed integrity validation"));
    }
    Ok(policy)
}
impl PolicyRepository for SqliteStore {
    fn current_policy(
        &self,
        project: &ProjectId,
    ) -> BoxFuture<'_, Result<ProjectPolicy, StoreError>> {
        let project = project.clone();
        self.perform(move |c| current_policy(c, &project))
    }
}
