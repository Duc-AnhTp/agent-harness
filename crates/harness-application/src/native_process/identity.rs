//! Existing Linux namespace-bound identity and canonical persisted text format.
//! Encoding/decoding are kept together; no platform-independent identity is claimed.

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub process_group_id: u32,
    pub start_ticks: u64,
    pub boot_id: String,
    /// The controller-visible Linux PID namespace inode. Identical numeric
    /// PIDs in another namespace never identify the previously owned process.
    pub pid_namespace: u64,
}

pub fn identity_text(identity: &ProcessIdentity) -> String {
    format!(
        "linux:{}:namespace:{}:pid:{}:start:{}:group:{}",
        identity.boot_id,
        identity.pid_namespace,
        identity.pid,
        identity.start_ticks,
        identity.process_group_id
    )
}
/// Strict namespace-bound OS identity decoding. Legacy identities without a
/// PID namespace and ordinary PID strings cannot enter automatic recovery.
pub fn parse_process_identity(text: &str) -> Option<ProcessIdentity> {
    let fields: Vec<&str> = text.split(':').collect();
    if fields.len() != 10
        || fields[0] != "linux"
        || fields[2] != "namespace"
        || fields[4] != "pid"
        || fields[6] != "start"
        || fields[8] != "group"
    {
        return None;
    }
    let boot = fields[1];
    let groups: Vec<&str> = boot.split('-').collect();
    if groups.iter().map(|g| g.len()).collect::<Vec<_>>() != [8, 4, 4, 4, 12]
        || !groups
            .iter()
            .all(|g| g.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return None;
    }
    let pid_namespace = fields[3].parse::<u64>().ok()?;
    let pid = fields[5].parse::<u32>().ok()?;
    let start_ticks = fields[7].parse::<u64>().ok()?;
    let process_group_id = fields[9].parse::<u32>().ok()?;
    if pid_namespace == 0 || pid <= 1 || process_group_id != pid || start_ticks == 0 {
        return None;
    }
    Some(ProcessIdentity {
        pid_namespace,
        pid,
        process_group_id,
        start_ticks,
        boot_id: boot.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_requires_full_identity_not_pid_or_changed_group() {
        let good = "linux:12345678-1234-1234-1234-1234567890ab:namespace:4026531836:pid:42:start:301:group:42";
        let identity = parse_process_identity(good).unwrap();
        assert_eq!(identity.start_ticks, 301);
        assert_eq!(identity_text(&identity), good);
        for bad in [
            "42",
            "linux:boot:start:pgid",
            "linux:12345678-1234-1234-1234-1234567890ab:namespace:4026531836:pid:42:start:301:group:43",
            "linux:12345678-1234-1234-1234-1234567890ab:pid:42:start:301:group:42",
            "linux:12345678-1234-1234-1234-1234567890ab:namespace:0:pid:42:start:301:group:42",
            "linux:12345678-1234-1234-1234-1234567890ab:namespace:4026531836:pid:1:start:301:group:1",
            "linux:12345678-1234-1234-1234-1234567890ab:namespace:4026531836:pid:42:start:0:group:42",
        ] {
            assert!(parse_process_identity(bad).is_none());
        }
    }
}
