//! Session ledger: counts each completed quest's reward exactly once and
//! persists the totals under %LOCALAPPDATA%\orb-farm\state.json so restarts do
//! not double-count the same quest.

use crate::payload::Quest;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RewardEvent {
    pub quest_id: String,
    pub name: String,
    pub reward: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    /// quest id -> reward amount already banked
    #[serde(default)]
    pub counted: BTreeMap<String, f64>,
    #[serde(default)]
    pub orbs: f64,
    #[serde(default)]
    pub completed: u64,
}

impl Ledger {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("orb-farm").join("state.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, body)
    }

    /// Record every completed quest not seen before. Returns the new rewards.
    pub fn observe(&mut self, quests: &[Quest]) -> Vec<RewardEvent> {
        let mut events = Vec::new();
        for q in quests {
            if q.completed_at.is_none() || q.id.is_empty() {
                continue;
            }
            if self.counted.contains_key(&q.id) {
                continue;
            }
            let reward = q.reward.unwrap_or(0.).max(0.);
            self.counted.insert(q.id.clone(), reward);
            self.orbs += reward;
            self.completed += 1;
            events.push(RewardEvent {
                quest_id: q.id.clone(),
                name: q.title(),
                reward,
            });
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn q(id: &str, completed: bool, reward: Option<f64>) -> Quest {
        let mut v = json!({"id": id, "name": format!("Quest {id}"), "task": "WATCH_VIDEO", "taskSupported": true});
        if completed {
            v["completedAt"] = json!("2026-12-27T11:30:00Z");
        }
        if let Some(r) = reward {
            v["reward"] = json!(r);
        }
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn each_completed_quest_is_banked_once() {
        let mut ledger = Ledger::default();
        let first = ledger.observe(&[q("a", true, Some(5.)), q("b", false, Some(10.)), q("c", true, Some(10.))]);
        assert_eq!(first.len(), 2);
        assert_eq!(ledger.orbs, 15.);
        assert_eq!(ledger.completed, 2);

        let again = ledger.observe(&[q("a", true, Some(5.)), q("c", true, Some(10.))]);
        assert!(again.is_empty());
        assert_eq!(ledger.orbs, 15.);
    }

    #[test]
    fn ledger_round_trips_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orb-farm").join("state.json");
        let mut ledger = Ledger::default();
        ledger.observe(&[q("a", true, Some(12.))]);
        ledger.save_to(&path).unwrap();
        let mut loaded = Ledger::load_from(&path);
        assert_eq!(loaded, ledger);
        assert!(loaded.observe(&[q("a", true, Some(12.))]).is_empty());
    }
}
