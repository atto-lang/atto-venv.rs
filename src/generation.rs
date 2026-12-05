//! Process-local metadata generation selection. Not a disk transaction,
//! artifact verifier, executable installer or launch authorization.
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Generation {
    lock_sha256: [u8; 32],
    artifact_sha256: [u8; 32],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PublishError { InvalidDigest, Stale, EpochExhausted, Poisoned }

impl Generation {
    /// Structural validation only; caller must independently verify bytes.
    pub fn new(lock_sha256: [u8;32], artifact_sha256: [u8;32]) -> Result<Self, PublishError> {
        if lock_sha256 == [0;32] || artifact_sha256 == [0;32] {
            return Err(PublishError::InvalidDigest);
        }
        Ok(Self { lock_sha256, artifact_sha256 })
    }
    pub fn lock_sha256(self) -> [u8;32] { self.lock_sha256 }
    pub fn artifact_sha256(self) -> [u8;32] { self.artifact_sha256 }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot { epoch: u64, selected: Option<Generation> }
impl Snapshot {
    pub fn epoch(self) -> u64 { self.epoch }
    pub fn selected(self) -> Option<Generation> { self.selected }
    /// Recover an already independently verified snapshot. Does not read disk.
    /// Epoch zero denotes the empty selection; nonzero requires a generation.
    pub fn from_parts(epoch:u64, selected:Option<Generation>) -> Option<Self> {
        if (epoch==0) != selected.is_none() { return None; }
        Some(Self { epoch, selected })
    }
}

/// Pure checked transition; rejected transitions leave the input unchanged.
pub fn transition(current: Snapshot, expected: Snapshot, candidate: Generation)
    -> Result<Snapshot, PublishError>
{
    if current != expected { return Err(PublishError::Stale); }
    let epoch = current.epoch.checked_add(1).ok_or(PublishError::EpochExhausted)?;
    Ok(Snapshot { epoch, selected: Some(candidate) })
}

/// Serializes the complete epoch+identity pair in one mutex critical section.
/// The expected snapshot is compared under the same lock as publication.
/// A poisoned lock fails closed; no recovery from uncertain memory state.
pub struct Selection { state: Mutex<Snapshot> }
impl Selection {
    pub fn new() -> Self { Self::from_snapshot(Snapshot { epoch:0, selected:None }) }
    pub fn from_snapshot(snapshot: Snapshot) -> Self { Self { state:Mutex::new(snapshot) } }
    pub fn snapshot(&self) -> Result<Snapshot, PublishError> {
        self.state.lock().map(|s|*s).map_err(|_|PublishError::Poisoned)
    }
    pub fn publish(&self, expected: Snapshot, candidate: Generation) -> Result<Snapshot, PublishError> {
        let mut guard = self.state.lock().map_err(|_|PublishError::Poisoned)?;
        let next = transition(*guard, expected, candidate)?;
        *guard = next;
        Ok(next)
    }
}
impl Default for Selection { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::{Arc, Barrier}, thread};
    fn g(n:u8) -> Generation { Generation::new([n;32],[n+1;32]).unwrap() }
    #[test]
    fn transition_refines_independent_widened_oracle() {
        let mut states=vec![Snapshot::from_parts(0,None).unwrap()];
        for epoch in [1,2,3,u64::MAX-1,u64::MAX] {
            for n in [1,2,3] { states.push(Snapshot::from_parts(epoch,Some(g(n))).unwrap()); }
        }
        let mut count=0; let mut accepted=0;
        for &current in &states { for &expected in &states { for n in [1,2,3] {
            let candidate=g(n);
            let got=transition(current,expected,candidate);
            let equal=current.epoch()==expected.epoch() && current.selected()==expected.selected();
            let wide=current.epoch() as u128 + 1;
            let oracle=if !equal { Err(PublishError::Stale) }
                else if wide>u64::MAX as u128 { Err(PublishError::EpochExhausted) }
                else { Ok(Snapshot::from_parts(wide as u64,Some(candidate)).unwrap()) };
            assert_eq!(got,oracle);
            let selection=Selection::from_snapshot(current);
            assert_eq!(selection.publish(expected,candidate),oracle);
            assert_eq!(selection.snapshot().unwrap(),oracle.unwrap_or(current));
            count+=1;accepted+=usize::from(got.is_ok());
        }}}
        assert_eq!((count,accepted),(768,39));
        println!("GENERATION_TRANSITIONS={count} ACCEPTED={accepted}");
    }
    #[test]
    fn two_writers_same_snapshot_and_fresh_retry() {
        for _ in 0..128 {
            let selection=Arc::new(Selection::new());
            let expected=selection.snapshot().unwrap();
            let barrier=Arc::new(Barrier::new(3));
            let mut joins=Vec::new();
            for n in [1,2] {
                let s=Arc::clone(&selection);let b=Arc::clone(&barrier);
                joins.push(thread::spawn(move||{b.wait();s.publish(expected,g(n))}));
            }
            barrier.wait();
            let result:Vec<_>=joins.into_iter().map(|t|t.join().unwrap()).collect();
            assert_eq!(result.iter().filter(|r|r.is_ok()).count(),1);
            assert_eq!(result.iter().filter(|r|**r==Err(PublishError::Stale)).count(),1);
            let latest=selection.snapshot().unwrap();assert_eq!(latest.epoch(),1);
            assert_eq!(result.iter().find_map(|r|r.as_ref().ok()).copied(),Some(latest));
            assert_eq!(selection.publish(expected,g(3)),Err(PublishError::Stale));
            assert_eq!(selection.snapshot().unwrap(),latest);
            let next=selection.publish(latest,g(3)).unwrap();
            assert_eq!((next.epoch(),next.selected()),(2,Some(g(3))));
        }
        println!("CONCURRENT_SAME_EPOCH_ROUNDS=128");
    }
    #[test]
    fn invalid_restore_overflow_and_poison_fail_closed() {
        assert_eq!(Generation::new([0;32],[1;32]),Err(PublishError::InvalidDigest));
        assert_eq!(Generation::new([1;32],[0;32]),Err(PublishError::InvalidDigest));
        assert!(Snapshot::from_parts(0,Some(g(1))).is_none());
        assert!(Snapshot::from_parts(1,None).is_none());
        let max=Snapshot::from_parts(u64::MAX,Some(g(1))).unwrap();
        let selection=Selection::from_snapshot(max);
        assert_eq!(selection.publish(max,g(2)),Err(PublishError::EpochExhausted));
        assert_eq!(selection.snapshot().unwrap(),max);
        let selection=Arc::new(Selection::new());
        let copy=Arc::clone(&selection);
        let expected=selection.snapshot().unwrap();
        assert!(thread::spawn(move||{let _guard=copy.state.lock().unwrap();panic!("intentional poisoning")}).join().is_err());
        assert_eq!(selection.snapshot(),Err(PublishError::Poisoned));
        assert_eq!(selection.publish(expected,g(1)),Err(PublishError::Poisoned));
    }
}
