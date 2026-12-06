use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Write};
use tabwriter::TabWriter;

#[derive(Deserialize, Default)]
pub struct Agent {
    agent_id: String,
    status: String,
    hostname: String,
    os: String,
    kernel_version: String,
    agent_version: String,
    max_concurrency: u32,
    peer_addr: String,
    first_registered_at: String,
    last_heartbeat_at: String,
}

impl Agent {
    fn fields(&self) -> [(&'static str, String); 10] {
        [
            ("agent_id", self.agent_id.escape_debug().to_string()),
            ("status", self.status.escape_debug().to_string()),
            ("hostname", self.hostname.escape_debug().to_string()),
            ("os", self.os.escape_debug().to_string()),
            (
                "kernel_version",
                self.kernel_version.escape_debug().to_string(),
            ),
            (
                "agent_version",
                self.agent_version.escape_debug().to_string(),
            ),
            ("max_concurrency", self.max_concurrency.to_string()),
            ("peer_addr", self.peer_addr.escape_debug().to_string()),
            (
                "first_registered_at",
                self.first_registered_at.escape_debug().to_string(),
            ),
            (
                "last_heartbeat_at",
                self.last_heartbeat_at.escape_debug().to_string(),
            ),
        ]
    }
}

pub enum Output {
    Json(Value),
    AgentList(Vec<Agent>),
    AgentDetail(Agent),
}

pub fn write_json(output: &mut dyn Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *output, value)?;
    writeln!(output)
}

impl Output {
    pub fn write(&self, output: &mut dyn Write) -> io::Result<()> {
        match self {
            Self::Json(value) => write_json(output, value),
            Self::AgentList(agents) => {
                let mut table = TabWriter::new(output);
                let header = Agent::default()
                    .fields()
                    .map(|(label, _)| label.to_ascii_uppercase())
                    .join("\t");
                writeln!(table, "{header}")?;
                for agent in agents {
                    let row = agent.fields().map(|(_, value)| value).join("\t");
                    writeln!(table, "{row}")?;
                }
                table.flush()
            }
            Self::AgentDetail(agent) => {
                let mut table = TabWriter::new(output);
                for (label, value) in agent.fields() {
                    writeln!(table, "{label}\t{value}")?;
                }
                table.flush()
            }
        }
    }
}
