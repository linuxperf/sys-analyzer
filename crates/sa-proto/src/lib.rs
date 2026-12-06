tonic::include_proto!("sys_analyzer.v1");

pub const SESSION_MESSAGE_LIMIT: usize = 9 * 1024 * 1024;

pub fn valid_agent_id(id: &str) -> bool {
    (1..=253).contains(&id.len())
        && !matches!(id, "." | "..")
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}
