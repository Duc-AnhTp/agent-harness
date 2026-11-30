use super::*;
use std::future::poll_fn;
use std::task::Poll;
use tokio::sync::oneshot;

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::test]
async fn executing_and_queued_operations_share_capacity_across_clones() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteStore::open_with_capacity(directory.path().join("state.sqlite3"), 2).unwrap();
    let first_store = store.clone();
    let queued_store = store.clone();
    let (started_tx, started_rx) = oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let first = tokio::spawn(async move {
        first_store
            .perform(move |connection| {
                let tx = connection.transaction().map_err(db)?;
                tx.execute("INSERT INTO projects VALUES('executing')", [])
                    .map_err(db)?;
                started_tx
                    .send(())
                    .map_err(|_| invalid("test waiter disconnected"))?;
                release_rx.recv_timeout(TEST_TIMEOUT).map_err(invalid)?;
                tx.commit().map_err(db)
            })
            .await
    });
    tokio::time::timeout(TEST_TIMEOUT, started_rx)
        .await
        .unwrap()
        .unwrap();

    let mut queued = queued_store.perform(|connection| {
        connection
            .execute("INSERT INTO projects VALUES('queued')", [])
            .map_err(db)?;
        Ok(())
    });
    // Poll once to admit the second operation. It must wait for the first
    // transaction's connection lock, while still occupying its own slot.
    poll_fn(|context| match queued.as_mut().poll(context) {
        Poll::Pending => Poll::Ready(()),
        Poll::Ready(result) => panic!("queued operation ran while connection was held: {result:?}"),
    })
    .await;
    let rejected = store
        .perform(|connection| {
            connection
                .execute("INSERT INTO projects VALUES('rejected')", [])
                .map_err(db)?;
            Ok(())
        })
        .await;
    assert!(matches!(rejected, Err(StoreError::Busy)));

    release_tx.send(()).unwrap();
    tokio::time::timeout(TEST_TIMEOUT, first)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    tokio::time::timeout(TEST_TIMEOUT, queued)
        .await
        .unwrap()
        .unwrap();
    let projects: Vec<String> = store
        .perform(|connection| {
            let mut statement = connection
                .prepare("SELECT project_id FROM projects ORDER BY project_id")
                .map_err(db)?;
            let projects = statement
                .query_map([], |row| row.get(0))
                .map_err(db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(db)?;
            Ok(projects)
        })
        .await
        .unwrap();
    assert_eq!(projects, ["executing", "queued"]);
}

#[tokio::test]
async fn dropping_caller_keeps_admission_until_its_transaction_finishes() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteStore::open_with_capacity(directory.path().join("state.sqlite3"), 1).unwrap();
    let caller_store = store.clone();
    let (started_tx, started_rx) = oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let caller = tokio::spawn(async move {
        caller_store
            .perform(move |connection| {
                let tx = connection.transaction().map_err(db)?;
                tx.execute("INSERT INTO projects VALUES('lost_ack')", [])
                    .map_err(db)?;
                started_tx
                    .send(())
                    .map_err(|_| invalid("test waiter disconnected"))?;
                release_rx.recv_timeout(TEST_TIMEOUT).map_err(invalid)?;
                tx.commit().map_err(db)
            })
            .await
    });
    tokio::time::timeout(TEST_TIMEOUT, started_rx)
        .await
        .unwrap()
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());

    let rejected = store
        .perform(|connection| {
            connection
                .execute("INSERT INTO projects VALUES('must_not_run')", [])
                .map_err(db)?;
            Ok(())
        })
        .await;
    assert!(matches!(rejected, Err(StoreError::Busy)));

    release_tx.send(()).unwrap();
    // Wait for the closure, rather than the cancelled caller. The semaphore
    // cannot release this slot until the connection guard and transaction end.
    let released = tokio::time::timeout(TEST_TIMEOUT, store.admission.acquire())
        .await
        .unwrap()
        .unwrap();
    drop(released);
    let (committed, rejected): (bool, bool) = store
        .perform(|connection| {
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE project_id='lost_ack'), \
                     EXISTS(SELECT 1 FROM projects WHERE project_id='must_not_run')",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(db)
        })
        .await
        .unwrap();
    assert!(committed, "caller cancellation must not fabricate rollback");
    assert!(!rejected, "an overloaded operation must never execute");
}

#[tokio::test]
async fn failed_operation_releases_capacity_for_the_next_caller() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteStore::open_with_capacity(directory.path().join("state.sqlite3"), 1).unwrap();
    let failed = store
        .perform::<()>(|connection| {
            let tx = connection.transaction().map_err(db)?;
            tx.execute("INSERT INTO projects VALUES('rolled_back')", [])
                .map_err(db)?;
            Err(invalid("deliberate rollback"))
        })
        .await;
    assert!(matches!(failed, Err(StoreError::Invalid(_))));
    let count: i64 = store
        .perform(|connection| {
            connection
                .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))
                .map_err(db)
        })
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn invalid_capacity_is_rejected_before_database_creation() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("not_created.sqlite3");
    for capacity in [0, usize::MAX] {
        assert!(matches!(
            SqliteStore::open_with_capacity(&path, capacity),
            Err(StoreError::Invalid(_))
        ));
        assert!(!path.exists());
    }
}
