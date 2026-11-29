//! A least-recently-used map bounded by the total byte size of its values.
use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::Arc;

pub struct ByteLru<K> {
    map: HashMap<K, (Arc<[u8]>, u64)>,
    order: BTreeMap<u64, K>,
    tick: u64,
    bytes: usize,
    budget: usize,
}

impl<K: Hash + Eq + Clone> ByteLru<K> {
    pub fn new(budget: usize) -> Self {
        ByteLru { map: HashMap::new(), order: BTreeMap::new(), tick: 0, bytes: 0, budget }
    }

    pub fn get(&mut self, k: &K) -> Option<Arc<[u8]>> {
        self.tick += 1;
        let tick = self.tick;
        let (v, t) = self.map.get_mut(k)?;
        self.order.remove(t);
        *t = tick;
        self.order.insert(tick, k.clone());
        Some(v.clone())
    }

    /// Insert (or refresh) `k`; a value larger than the whole budget is not kept.
    pub fn put(&mut self, k: K, v: Arc<[u8]>) {
        if let Some((old, t)) = self.map.remove(&k) {
            self.order.remove(&t);
            self.bytes -= old.len();
        }
        if v.len() > self.budget {
            return;
        }
        self.tick += 1;
        self.bytes += v.len();
        self.order.insert(self.tick, k.clone());
        self.map.insert(k, (v, self.tick));
        while self.bytes > self.budget {
            let Some((_, oldest)) = self.order.pop_first() else { break };
            if let Some((v, _)) = self.map.remove(&oldest) {
                self.bytes -= v.len();
            }
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.map.len()
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(n: usize) -> Arc<[u8]> {
        vec![0u8; n].into()
    }

    #[test]
    fn evicts_least_recent_by_bytes() {
        let mut l = ByteLru::new(10);
        l.put("a", v(4));
        l.put("b", v(4));
        assert!(l.get(&"a").is_some()); // a is now newer than b
        l.put("c", v(4)); // 12 > 10: drop b
        assert!(l.get(&"b").is_none());
        assert!(l.get(&"a").is_some() && l.get(&"c").is_some());
        assert_eq!(l.bytes(), 8);
        l.put("a", v(2)); // refresh with a new size
        assert_eq!(l.bytes(), 6);
        l.put("huge", v(11));
        assert!(l.get(&"huge").is_none());
        assert_eq!(l.len(), 2);
    }
}
