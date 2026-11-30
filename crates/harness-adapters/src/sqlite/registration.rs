//! Run registration and consistent read transactions.
use super::queries as sql;
use super::*;
use serde_json::json;

impl SqliteStore {
    pub(super) fn create_run_tx(
        &self,
        principal: &AuthenticatedPrincipal,
        registration: RunRegistration,
    ) -> BoxFuture<'_, Result<RunView, StoreError>> {
        let principal = principal.id().clone();
        self.perform(move |connection| {
            let canonical = contract_bytes(&registration.contract)?;
            if digest_bytes(&canonical)? != *registration.contract.digest() {
                return Err(invalid(
                    "contract digest does not match canonical definition",
                ));
            }
            if registration.title.is_empty() || registration.title.trim() != registration.title {
                return Err(invalid("invalid task title"));
            }
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            let policy = current_policy(&tx, registration.scope.project_id())?;
            if policy.owner != principal {
                return Err(StoreError::AuthorizationDenied(
                    "intake principal is not the project owner",
                ));
            }
            let contract = &registration.contract;
            let scope = &registration.scope;
            let inserted = tx
                .execute(
                    sql::INSERT_CONTRACT,
                    params![
                        contract.digest().as_str(),
                        contract.id().as_str(),
                        number(contract.version())?,
                        String::from_utf8(canonical.clone()).map_err(invalid)?
                    ],
                )
                .map_err(db)?;
            if inserted == 1 {
                for requirement in contract.requirements() {
                    tx.execute(
                        sql::INSERT_REQUIREMENT,
                        params![
                            contract.digest().as_str(),
                            requirement.criterion_id().as_str(),
                            requirement.checker().verifier_id().as_str(),
                            requirement.checker().version(),
                            requirement.checker().digest().as_str(),
                            expected_json(requirement.expected())?,
                            coverage_json(requirement.coverage())?
                        ],
                    )
                    .map_err(db)?;
                }
            } else {
                let old: String = tx
                    .query_row(
                        sql::SELECT_CONTRACT_DOCUMENT,
                        [contract.digest().as_str()],
                        |r| r.get(0),
                    )
                    .map_err(db)?;
                if old.as_bytes() != canonical {
                    return Err(invalid("contract registry content mismatch"));
                }
            }
            tx.execute(
                sql::INSERT_TASK,
                params![
                    scope.project_id().as_str(),
                    scope.task_id().as_str(),
                    number(scope.task_version())?,
                    contract.digest().as_str(),
                    registration.title
                ],
            )
            .map_err(db)?;
            let (bound, title, life): (String, String, String) = tx
                .query_row(
                    sql::SELECT_TASK_BINDING,
                    params![
                        scope.project_id().as_str(),
                        scope.task_id().as_str(),
                        number(scope.task_version())?
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(db)?;
            if bound != contract.digest().as_str()
                || title != registration.title
                || life != "active"
            {
                return Err(StoreError::Conflict);
            }
            tx.execute(
                sql::INSERT_RUN,
                params![
                    scope.run_id().as_str(),
                    scope.project_id().as_str(),
                    scope.task_id().as_str(),
                    number(scope.task_version())?,
                    contract.digest().as_str(),
                    policy.digest.as_str(),
                    number(policy.run_token_limit)?
                ],
            )
            .map_err(db)?;
            append_event(
                &tx,
                scope.run_id(),
                "run_registered",
                json!({
                    "contract_digest": contract.digest().as_str(),
                    "policy_digest": policy.digest.as_str()
                }),
            )?;
            let view = run_view(&tx, scope.run_id())?;
            tx.commit().map_err(db)?;
            Ok(view)
        })
    }
    pub(super) fn load_run_tx(&self, run: &RunId) -> BoxFuture<'_, Result<RunView, StoreError>> {
        let run = run.clone();
        self.perform(move |c| {
            let tx = c.transaction().map_err(db)?;
            let result = run_view(&tx, &run)?;
            tx.commit().map_err(db)?;
            Ok(result)
        })
    }
    pub(super) fn load_contract_tx(
        &self,
        run: &RunId,
    ) -> BoxFuture<'_, Result<AcceptanceContract, StoreError>> {
        let run = run.clone();
        self.perform(move |c| {
            let row: Option<(String, String)> = c
                .query_row(sql::SELECT_RUN_CONTRACT, [run.as_str()], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()
                .map_err(db)?;
            let (document, digest) = row.ok_or(StoreError::NotFound)?;
            let contract = parse_contract(document.as_bytes())?;
            if contract.digest().as_str() != digest
                || contract_bytes(&contract)? != document.as_bytes()
            {
                return Err(invalid("stored contract integrity failure"));
            }
            Ok(contract)
        })
    }
}
