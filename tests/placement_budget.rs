//! Bounded abstract placement/accounting model; not a compiler or allocator proof.
use std::collections::{BTreeSet, VecDeque};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Place { #[default] None, Stack, Continuation, Heap }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Value { place: Place, size: u8, borrowed: bool }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct State { values: [Value; 2], suspended: bool }
const BUDGET: u8 = 3;
const OPS: [Op; 7] = [Op::AllocStack,Op::AllocHeap,Op::Release,Op::Borrow,Op::Unborrow,Op::Suspend,Op::Resume];
#[derive(Clone, Copy, Debug)]
enum Op { AllocStack,AllocHeap,Release,Borrow,Unborrow,Suspend,Resume }
fn used(s: State, p: Place) -> u8 {
    s.values.iter().filter(|v| v.place == p).map(|v| v.size).sum()
}
fn valid(s: State) -> bool {
    s.values.iter().all(|v| {
        (if v.place == Place::None { v.size == 0 && !v.borrowed } else { (1..=2).contains(&v.size) }) &&
        (!s.suspended || v.place != Place::Stack)
    }) && [Place::Stack, Place::Continuation, Place::Heap].iter().all(|&p| used(s,p) <= BUDGET)
}
fn step(s: State, op: Op, slot: usize, size: u8) -> Option<State> {
    let mut t = s;
    let v = s.values[slot];
    match op {
        Op::AllocStack | Op::AllocHeap => {
            let p = if matches!(op, Op::AllocStack) { Place::Stack } else { Place::Heap };
            if s.suspended || v.place != Place::None || !(1..=2).contains(&size) || size > BUDGET - used(s,p) { return None; }
            t.values[slot] = Value { place:p,size,borrowed:false };
        }
        Op::Release => { if s.suspended || v.place == Place::None || v.borrowed { return None; } t.values[slot]=Value::default(); }
        Op::Borrow => { if s.suspended || v.place == Place::None || v.borrowed { return None; } t.values[slot].borrowed=true; }
        Op::Unborrow => { if s.suspended || !v.borrowed { return None; } t.values[slot].borrowed=false; }
        Op::Suspend => {
            if s.suspended || s.values.iter().any(|v| v.borrowed) || used(s,Place::Stack)>BUDGET-used(s,Place::Continuation) { return None; }
            for v in &mut t.values { if v.place==Place::Stack {v.place=Place::Continuation;} }
            t.suspended=true;
        }
        Op::Resume => {
            if !s.suspended || used(s,Place::Continuation)>BUDGET-used(s,Place::Stack) { return None; }
            for v in &mut t.values { if v.place==Place::Continuation {v.place=Place::Stack;} }
            t.suspended=false;
        }
    }
    Some(t)
}
#[test]
fn exhaustive_budget_and_liveness() {
    let start=State::default();
    let mut seen=BTreeSet::from([start]);
    let mut todo=VecDeque::from([start]);
    let (mut edges,mut accepted,mut rejected,mut moved)=(0,0,0,0);
    while let Some(s)=todo.pop_front() {
        assert!(valid(s));
        for op in OPS { for slot in 0..2 { for size in 0..=3 {
            edges+=1;
            if let Some(t)=step(s,op,slot,size) {
                accepted+=1; assert!(valid(t));
                if matches!(op,Op::Suspend|Op::Resume) {
                    moved+=1;
                    assert_eq!(used(s,Place::Heap),used(t,Place::Heap));
                    assert_eq!(used(s,Place::Stack)+used(s,Place::Continuation),used(t,Place::Stack)+used(t,Place::Continuation));
                    for i in 0..2 { assert_eq!(s.values[i].size,t.values[i].size); assert_eq!(s.values[i].borrowed,t.values[i].borrowed); }
                }
                if seen.insert(t) {todo.push_back(t);}
            } else {rejected+=1;}
        }}}
    }
    assert_eq!((seen.len(),edges,accepted,rejected,moved),(96,5376,1200,4176,368));
    println!("PLACEMENT_MODEL states=96 transitions=5376 accepted=1200 rejected=4176 moves=368");
}
#[test]
fn negative_controls() {
    let s=step(State::default(),Op::AllocStack,0,2).unwrap();
    assert!(step(s,Op::AllocStack,1,2).is_none());
    let s=step(s,Op::AllocHeap,1,2).unwrap();
    let borrowed=step(s,Op::Borrow,0,0).unwrap();
    assert!(step(borrowed,Op::Suspend,0,0).is_none());
    let s=step(s,Op::Suspend,0,0).unwrap();
    let mut mutant=s; mutant.values[0].place=Place::Stack; assert!(!valid(mutant));
    mutant=s; mutant.values[1]=Value{place:Place::Continuation,size:2,borrowed:false}; assert!(!valid(mutant));
    assert!(step(s,Op::Resume,0,0).is_some());
    println!("PLACEMENT_MODEL negative_controls=4/4");
}
