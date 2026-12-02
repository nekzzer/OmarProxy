use anyhow::{ensure, Result};
use std::collections::{HashMap, HashSet};
#[derive(Debug)]
pub struct RegistryMap {
    pub to_client: Vec<i32>,
    pub to_server: Vec<i32>,
}
impl RegistryMap {
    pub fn build(server: &[String], client: &[String]) -> Result<Self> {
        fn index(names: &[String]) -> Result<HashMap<&str, i32>> {
            ensure!(names.len() <= 1_000_000, "Registry too large");
            let mut result = HashMap::new();
            for (i, name) in names.iter().enumerate() {
                ensure!(
                    result.insert(name.as_str(), i as i32).is_none(),
                    "Duplicate registry key {name}"
                );
            }
            Ok(result)
        }
        let source = index(server)?;
        let target = index(client)?;
        Ok(Self {
            to_client: server
                .iter()
                .map(|n| target.get(n.as_str()).copied().unwrap_or(-1))
                .collect(),
            to_server: client
                .iter()
                .map(|n| source.get(n.as_str()).copied().unwrap_or(-1))
                .collect(),
        })
    }

    pub fn tag_to_client(&self, entries: &[i32]) -> Result<(Vec<i32>, usize)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut removed = 0;
        for old in entries {
            ensure!(*old >= 0, "Negative registry ID");
            let mapped = *self
                .to_client
                .get(*old as usize)
                .ok_or_else(|| anyhow::anyhow!("Registry ID out of range"))?;
            if mapped < 0 {
                removed += 1
            } else if seen.insert(mapped) {
                out.push(mapped)
            }
        }
        Ok((out, removed))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn order_is_not_identity() {
        let m = RegistryMap::build(&names(&["a", "b", "new"]), &names(&["b", "a", "old"])).unwrap();
        assert_eq!(m.to_client, vec![1, 0, -1]);
        assert_eq!(m.to_server, vec![1, 0, -1]);
    }
    #[test]
    fn duplicate_rejected() {
        assert!(RegistryMap::build(&names(&["a", "a"]), &names(&["a"])).is_err());
    }
    #[test]
    fn tags_report_loss() {
        let m = RegistryMap::build(&names(&["a", "b"]), &names(&["a"])).unwrap();
        assert_eq!(m.tag_to_client(&[0, 1, 0]).unwrap(), (vec![0], 1));
        assert!(m.tag_to_client(&[2]).is_err());
    }
}
