/// Documentation-based catalog; none of these adapters is enabled in this skeleton.
#[derive(Clone, Copy, Debug)]
pub struct EngineDescriptor {
    pub id: &'static str,
    pub executable: &'static str,
    pub planned_transport: &'static str,
    pub local_capabilities: &'static str,
    pub implementation: &'static str,
}

pub const ENGINE_CATALOG: [EngineDescriptor; 3] = [
    EngineDescriptor {
        id: "codex",
        executable: "codex",
        planned_transport: "exec-jsonl; app-server later",
        local_capabilities: "unprobed",
        implementation: "not_implemented",
    },
    EngineDescriptor {
        id: "claude",
        executable: "claude",
        planned_transport: "print-stream-json",
        local_capabilities: "unprobed",
        implementation: "not_implemented",
    },
    EngineDescriptor {
        id: "agy",
        executable: "agy",
        planned_transport: "headless-stream-json; ACP later",
        local_capabilities: "unprobed",
        implementation: "not_implemented",
    },
];
