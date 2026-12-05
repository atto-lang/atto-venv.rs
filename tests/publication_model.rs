//! Finite reference model of two writers and an immutable published name.
//! Abstract digest equality and atomic link; not proof of filesystem or SHA-256.
use std::collections::{BTreeSet,VecDeque};
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
enum Phase { Start, Verified, Accepted, Rejected, Interrupted }
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
enum Object { Absent, Valid, Invalid }
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
struct State { dest:Object, writer:[Phase;2] }
fn successors(s:State, inputs:[bool;2], mutant:bool)->Vec<State>{
    let mut out=Vec::new();
    for i in 0..2 {
        let mut t=s;
        match s.writer[i] {
            Phase::Start=>{
                t.writer[i]=if inputs[i]||mutant{Phase::Verified}else{Phase::Rejected};
                out.push(t);
                t=s;t.writer[i]=Phase::Interrupted;out.push(t);
            }
            Phase::Verified=>{
                t.writer[i]=if s.dest==Object::Invalid{Phase::Rejected}else{Phase::Accepted};
                if s.dest==Object::Absent{t.dest=if inputs[i]{Object::Valid}else{Object::Invalid};}
                out.push(t);
                t=s;t.writer[i]=Phase::Interrupted;out.push(t);
            }
            _=>()
        }
    }
    out
}
fn explore(initial:Object, inputs:[bool;2], mutant:bool)->(usize,usize,bool){
    let start=State{dest:initial,writer:[Phase::Start;2]};
    let mut seen=BTreeSet::from([start]);let mut queue=VecDeque::from([start]);let mut edges=0;
    while let Some(s)=queue.pop_front(){
        for t in successors(s,inputs,mutant){
            edges+=1;
            if (s.dest!=Object::Absent && t.dest!=s.dest)
                || (initial!=Object::Invalid && t.dest==Object::Invalid)
                || (0..2).any(|i|t.writer[i]==Phase::Accepted&&(!inputs[i]||t.dest!=Object::Valid)){
                return (seen.len(),edges,false)
            }
            if seen.insert(t){queue.push_back(t);}
        }
    }
    (seen.len(),edges,true)
}
#[test]
fn all_publication_interleavings_preserve_invariants(){
    let(mut states,mut edges)=(0,0);
    for initial in [Object::Absent,Object::Valid,Object::Invalid]{
        for a in [false,true]{for b in [false,true]{
            let(s,e,ok)=explore(initial,[a,b],false);assert!(ok);
            states+=s;edges+=e;
        }}
    }
    println!("PUBLICATION_MODEL scenarios=12 states={states} transitions={edges}");
    assert!(states>0&&edges>0);
}
#[test]
fn bypassed_digest_check_is_detected(){
    assert!(!explore(Object::Absent,[false,true],true).2);
    println!("PUBLICATION_NEGATIVE controls=1/1");
}
