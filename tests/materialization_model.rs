//! Bounded lock-keyed data publication model. Assumes collision-free abstract
//! identities, an atomic no-replace publication, and truthful digest checks.
//! The selector is never an executable admission decision.
use std::collections::{BTreeSet,VecDeque};
#[derive(Clone,Copy,Debug,Eq,PartialEq,Ord,PartialOrd)]
enum Phase { Start, Staged(u8), Done, Rejected, Interrupted }
#[derive(Clone,Copy,Debug,Eq,PartialEq,Ord,PartialOrd)]
struct State { current:u8, objects:[Option<u8>;2], writers:[Phase;2] }
#[derive(Clone,Copy)]
enum Mode { Normal, AliasLock, Unverified }
fn selection(s:State, mode:Mode)->Option<u8>{
    match mode {
        Mode::AliasLock=>s.objects.into_iter().flatten().next(),
        _=>s.objects[s.current as usize],
    }
}
fn explore(initial:u8,inputs:[bool;2],mode:Mode)->(usize,usize,bool){
    let start=State{current:initial,objects:[None;2],writers:[Phase::Start;2]};
    let mut seen=BTreeSet::from([start]);let mut queue=VecDeque::from([start]);let mut edges=0;
    while let Some(s)=queue.pop_front(){
        let mut next=Vec::new();
        let mut change=s;change.current=1-s.current;next.push(change);
        for i in 0..2 {
            let mut t=s;
            match s.writers[i] {
                Phase::Start=>{
                    t.writers[i]=if inputs[i]||matches!(mode,Mode::Unverified){Phase::Staged(s.current)}else{Phase::Rejected};next.push(t);
                    t=s;t.writers[i]=Phase::Interrupted;next.push(t);
                }
                Phase::Staged(k)=>{
                    t.writers[i]=Phase::Done;
                    if t.objects[k as usize].is_none(){t.objects[k as usize]=Some(if inputs[i]{k}else{2});}
                    next.push(t);
                    t=s;t.writers[i]=Phase::Interrupted;next.push(t);
                }
                _=>()
            }
        }
        for t in next{
            edges+=1;
            if (0..2).any(|i|s.objects[i].is_some()&&t.objects[i]!=s.objects[i])
                || (0..2).any(|i|t.objects[i].is_some_and(|v|v!=i as u8))
                || selection(t,mode).is_some_and(|k|k!=t.current) {
                return (seen.len(),edges,false);
            }
            if seen.insert(t){queue.push_back(t);}
        }
    }
    (seen.len(),edges,true)
}
#[test]
fn all_lock_switch_and_publication_interleavings(){
    let(mut states,mut transitions)=(0,0);
    for initial in [0,1]{for a in [false,true]{for b in [false,true]{
        let(s,t,ok)=explore(initial,[a,b],Mode::Normal);assert!(ok);states+=s;transitions+=t;
    }}}
    println!("LOCK_KEY_MODEL scenarios=8 states={states} transitions={transitions}");
    assert!(states>0&&transitions>0);
}
#[test]
fn broken_lock_selector_and_digest_bypass_detected(){
    assert!(!explore(0,[true,true],Mode::AliasLock).2);
    assert!(!explore(0,[false,true],Mode::Unverified).2);
    println!("LOCK_KEY_NEGATIVE controls=2/2");
}
