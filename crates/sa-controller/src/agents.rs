use chrono::{DateTime, Utc};
use sa_proto::valid_agent_id;
use serde::Serialize;
use std::{collections::BTreeMap, net::IpAddr};
use uuid::Uuid;

#[derive(Clone, Serialize)]
pub struct AgentMetadata {
    pub agent_id: String,
    pub hostname: String,
    pub os: String,
    pub kernel_version: String,
    pub agent_version: String,
    pub max_concurrency: u32,
}

#[derive(Clone)]
pub struct AgentRegistration {
    pub metadata: AgentMetadata,
    pub instance_id: String,
}

#[derive(Clone, Serialize)]
struct AgentDetails {
    #[serde(flatten)]
    metadata: AgentMetadata,
    peer_addr: IpAddr,
    first_registered_at: DateTime<Utc>,
    last_heartbeat_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct Agent {
    #[serde(flatten)]
    details: AgentDetails,
    status: AgentStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum AgentStatus {
    Online,
    Offline,
}

struct AgentRecord {
    details: AgentDetails,
    session_id: Option<Uuid>,
}

impl AgentRecord {
    fn snapshot(&self) -> Agent {
        Agent {
            details: self.details.clone(),
            status: if self.session_id.is_some() {
                AgentStatus::Online
            } else {
                AgentStatus::Offline
            },
        }
    }
}

pub struct Agents {
    records: BTreeMap<String, AgentRecord>,
    capacity: usize,
}

#[derive(Debug)]
pub enum RegistrationError {
    InvalidAgentId,
    InvalidMetadata,
    AlreadyOnline,
    CapacityReached,
}

impl Agents {
    pub fn new(capacity: usize) -> Self {
        Self {
            records: BTreeMap::new(),
            capacity,
        }
    }

    pub fn register(
        &mut self,
        registration: AgentRegistration,
        peer_addr: IpAddr,
        now: DateTime<Utc>,
    ) -> Result<Uuid, RegistrationError> {
        validate(&registration)?;
        let first_registered_at = match self.records.get(&registration.metadata.agent_id) {
            Some(record) if record.session_id.is_some() => {
                return Err(RegistrationError::AlreadyOnline);
            }
            Some(record) => record.details.first_registered_at,
            None if self.records.len() >= self.capacity => {
                return Err(RegistrationError::CapacityReached);
            }
            None => now,
        };

        let session_id = Uuid::new_v4();
        let agent_id = registration.metadata.agent_id.clone();
        let details = AgentDetails {
            metadata: registration.metadata,
            peer_addr,
            first_registered_at,
            last_heartbeat_at: now,
        };
        self.records.insert(
            agent_id,
            AgentRecord {
                details,
                session_id: Some(session_id),
            },
        );
        Ok(session_id)
    }

    fn current(&mut self, agent_id: &str, session_id: Uuid) -> Option<&mut AgentRecord> {
        self.records
            .get_mut(agent_id)
            .filter(|record| record.session_id == Some(session_id))
    }

    pub fn refresh(&mut self, agent_id: &str, session_id: Uuid, now: DateTime<Utc>) {
        if let Some(record) = self.current(agent_id, session_id) {
            record.details.last_heartbeat_at = now;
        }
    }

    pub fn disconnect(&mut self, agent_id: &str, session_id: Uuid) {
        if let Some(record) = self.current(agent_id, session_id) {
            record.session_id = None;
        }
    }

    pub fn list(&self) -> Vec<Agent> {
        self.records.values().map(AgentRecord::snapshot).collect()
    }

    pub fn get(&self, agent_id: &str) -> Option<Agent> {
        self.records.get(agent_id).map(AgentRecord::snapshot)
    }
}

fn validate(registration: &AgentRegistration) -> Result<(), RegistrationError> {
    let metadata = &registration.metadata;
    if !valid_agent_id(&metadata.agent_id) {
        return Err(RegistrationError::InvalidAgentId);
    }

    let strings = [
        &registration.instance_id,
        &metadata.hostname,
        &metadata.os,
        &metadata.kernel_version,
        &metadata.agent_version,
    ];
    if strings
        .iter()
        .any(|field| !(1..=1024).contains(&field.len()))
        || metadata.max_concurrency == 0
    {
        return Err(RegistrationError::InvalidMetadata);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_session_cannot_refresh_or_clear_a_replacement_session() {
        let mut agents = Agents::new(1);
        let first = "2026-01-01T00:00:00Z".parse().unwrap();
        let second = "2026-01-01T00:00:01Z".parse().unwrap();
        let replacement_heartbeat = "2026-01-01T00:00:02Z".parse().unwrap();
        let stale_heartbeat = "2026-01-01T00:00:03Z".parse().unwrap();
        let registration = AgentRegistration {
            metadata: AgentMetadata {
                agent_id: "worker".to_owned(),
                hostname: "worker.example".to_owned(),
                os: "Linux".to_owned(),
                kernel_version: "6.16.2".to_owned(),
                agent_version: "1.2.3".to_owned(),
                max_concurrency: 8,
            },
            instance_id: "instance".to_owned(),
        };
        let old_peer = "127.0.0.1".parse().unwrap();
        let new_peer = "127.0.0.2".parse().unwrap();
        let old_session = agents
            .register(registration.clone(), old_peer, first)
            .unwrap();
        agents.disconnect("worker", old_session);
        let new_session = agents.register(registration, new_peer, second).unwrap();
        agents.refresh("worker", new_session, replacement_heartbeat);

        agents.refresh("worker", old_session, stale_heartbeat);
        agents.disconnect("worker", old_session);
        let agent = agents.get("worker").unwrap();
        assert!(matches!(agent.status, AgentStatus::Online));
        assert_eq!(agent.details.first_registered_at, first);
        assert_eq!(agent.details.last_heartbeat_at, replacement_heartbeat);
        assert_eq!(agent.details.peer_addr, new_peer);
    }
}
