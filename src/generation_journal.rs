//! Bounded append-only metadata journal. Cooperating writers, trusted directory.
//! No artifact authentication, hostile writer defense, or power-loss guarantee.
use std::{fs,io::{self,Read,Write},path::{Path,PathBuf},sync::atomic::{AtomicU64,Ordering}};
const MAGIC:&[u8;8]=b"ATTOGEN1";
const SIZE:usize=8+8+64+64;
const LIMIT:u64=4096;
static NEXT:AtomicU64=AtomicU64::new(0);
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Identity { pub lock:[u8;32],pub artifact:[u8;32] }
impl Identity {
    fn valid(self)->bool { self.lock!=[0;32] && self.artifact!=[0;32] }
    fn empty()->Self {Self{lock:[0;32],artifact:[0;32]}}
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Head { pub epoch:u64,pub identity:Identity }
impl Head {
    pub fn empty()->Self{Self{epoch:0,identity:Identity::empty()}}
    fn valid(self)->bool {if self.epoch==0{self.identity==Identity::empty()}else{self.identity.valid()}}
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Outcome { Published(Head), AlreadyAdvanced }
fn bad(msg:&str)->io::Error {io::Error::new(io::ErrorKind::InvalidData,msg)}
fn link(m:&fs::Metadata)->bool {
    #[cfg(windows)] {use std::os::windows::fs::MetadataExt;m.file_attributes()&0x400!=0||m.file_type().is_symlink()}
    #[cfg(not(windows))] {m.file_type().is_symlink()}
}
fn dir(p:&Path)->io::Result<()> {let m=fs::symlink_metadata(p)?;if !m.is_dir()||link(&m){return Err(bad("journal requires a real directory"));}Ok(())}
fn name(epoch:u64)->String {format!("generation-{epoch:020}.record")}
fn record(old:Head,new:Identity)->[u8;SIZE] {
    let mut bytes=[0;SIZE];bytes[..8].copy_from_slice(MAGIC);
    bytes[8..16].copy_from_slice(&(old.epoch+1).to_be_bytes());
    bytes[16..48].copy_from_slice(&old.identity.lock);bytes[48..80].copy_from_slice(&old.identity.artifact);
    bytes[80..112].copy_from_slice(&new.lock);bytes[112..144].copy_from_slice(&new.artifact);bytes
}
fn decode(old:Head,bytes:&[u8])->io::Result<Head>{
    if bytes.len()!=SIZE||&bytes[..8]!=MAGIC{return Err(bad("bad journal record"));}
    let epoch=u64::from_be_bytes(bytes[8..16].try_into().unwrap());
    let prev=Identity{lock:bytes[16..48].try_into().unwrap(),artifact:bytes[48..80].try_into().unwrap()};
    let identity=Identity{lock:bytes[80..112].try_into().unwrap(),artifact:bytes[112..144].try_into().unwrap()};
    if old.epoch.checked_add(1)!=Some(epoch)||prev!=old.identity||!identity.valid(){return Err(bad("broken generation chain"));}
    Ok(Head{epoch,identity})
}
fn read_record(p:&Path)->io::Result<Vec<u8>> {
    let m=fs::symlink_metadata(p)?;
    if !m.is_file()||link(&m)||m.len()!=SIZE as u64{return Err(bad("invalid record file"));}
    let mut b=Vec::with_capacity(SIZE+1);
    fs::File::open(p)?.take((SIZE+1) as u64).read_to_end(&mut b)?;
    if b.len()!=SIZE{return Err(bad("truncated or oversized record"));}
    Ok(b)
}
fn stage_name(s:&str)->bool {
    let Some(rest)=s.strip_prefix(".stage-") else{return false};
    let Some((pid,id))=rest.split_once('-') else{return false};
    !pid.is_empty()&&!id.is_empty()&&pid.len()<=10&&id.len()<=20
        &&pid.bytes().all(|b|b.is_ascii_digit())&&id.bytes().all(|b|b.is_ascii_digit())
}
/// Recover a complete visible prefix. A concurrent append may cause a
/// transient error; retry from a new scan, never infer an empty state.
pub fn recover(p:&Path)->io::Result<Head>{
    dir(p)?;let mut epochs=Vec::new();let mut entries=0u64;
    for ent in fs::read_dir(p)? {
        let ent=ent?;entries+=1;
        if entries>LIMIT*2{return Err(bad("journal scan limit exceeded"));}
        let s=ent.file_name().into_string().map_err(|_|bad("non-UTF8 journal entry"))?;
        if stage_name(&s){continue}
        let n=s.strip_prefix("generation-").and_then(|s|s.strip_suffix(".record"))
            .ok_or_else(||bad("unexpected journal entry"))?;
        if n.len()!=20||!n.bytes().all(|b|b.is_ascii_digit()){return Err(bad("noncanonical record name"));}
        let epoch=n.parse::<u64>().map_err(|_|bad("invalid epoch"))?;
        if epoch==0||epoch>LIMIT||s!=name(epoch){return Err(bad("record epoch outside supported journal capacity"));}
        epochs.push(epoch);
    }
    epochs.sort_unstable();let mut old=Head::empty();
    for epoch in epochs {
        if old.epoch+1!=epoch{return Err(bad("missing generation record"));}
        old=decode(old,&read_record(&p.join(name(epoch)))?)?;
    }
    Ok(old)
}
struct Stage(PathBuf);
impl Drop for Stage {fn drop(&mut self){let _=fs::remove_file(&self.0);}}
/// Atomic no-replacement append on supporting filesystems. The stage is
/// synced before linking; directory durability is intentionally not claimed.
/// A failed append must not be retried against an assumed empty journal.
pub fn publish(p:&Path,expected:Head,candidate:Identity)->io::Result<Outcome>{
    if !expected.valid()||!candidate.valid(){return Err(bad("invalid publication identity"));}
    let old=recover(p)?;
    if old!=expected{return Ok(Outcome::AlreadyAdvanced)}
    if old.epoch>=LIMIT{return Err(bad("journal capacity exhausted"));}
    let new=Head{epoch:old.epoch+1,identity:candidate};
    let mut staged=None;
    for _ in 0..128{
        let path=p.join(format!(".stage-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        match fs::OpenOptions::new().write(true).create_new(true).open(&path){
            Ok(f)=>{staged=Some((Stage(path),f));break},
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e),
        }
    }
    let (tmp,mut file)=staged.ok_or_else(||bad("staging attempts exhausted"))?;
    file.write_all(&record(old,candidate))?;file.sync_all()?;drop(file);
    match fs::hard_link(&tmp.0,p.join(name(new.epoch))){
        Ok(())=>Ok(Outcome::Published(new)),
        Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{
            // Corrupt preexisting record is an error, not a successful race.
            let observed=recover(p)?;
            if observed.epoch>=new.epoch{Ok(Outcome::AlreadyAdvanced)}else{Err(bad("unresolved publication race"))}
        },
        Err(e)=>Err(e),
    }
}

#[cfg(test)]
mod tests{
    use super::*;use std::sync::{Arc,Barrier};
    struct Root(PathBuf);
    impl Root{fn new()->Self{loop{let p=std::env::temp_dir().join(format!("atto-journal-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));match fs::create_dir(&p){Ok(())=>return Self(p),Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,Err(e)=>panic!("{e}")}}}}
    impl Drop for Root{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn id(n:u8)->Identity{Identity{lock:[n;32],artifact:[n+1;32]}}
    fn append(p:&Path,old:Head,n:u8)->Head{match publish(p,old,id(n)).unwrap(){Outcome::Published(h)=>h,_=>panic!("unexpected race")}}
    #[test]fn recover_prefix_and_refuse_stale(){
        let r=Root::new();let mut old=Head::empty();assert_eq!(recover(&r.0).unwrap(),old);
        for n in 1..=32{let next=append(&r.0,old,n);assert_eq!(recover(&r.0).unwrap(),next);assert_eq!(publish(&r.0,old,id(100)).unwrap(),Outcome::AlreadyAdvanced);old=next;}
        assert_eq!(fs::read_dir(&r.0).unwrap().count(),32);
    }
    #[test]fn interruption_and_malformed_records(){
        let r=Root::new();let a=append(&r.0,Head::empty(),1);
        // Unlinked partial and complete stages are inert after interruption.
        fs::write(r.0.join(".stage-1-1"),b"partial").unwrap();
        fs::write(r.0.join(".stage-1-2"),record(a,id(2))).unwrap();
        assert_eq!(recover(&r.0).unwrap(),a);
        let b=append(&r.0,a,2);assert_eq!(recover(&r.0).unwrap(),b);
        let path=r.0.join(name(2));let bytes=fs::read(&path).unwrap();
        for len in 0..SIZE{fs::write(&path,&bytes[..len]).unwrap();assert!(recover(&r.0).is_err());}
        fs::write(&path,[bytes.as_slice(),&[0]].concat()).unwrap();assert!(recover(&r.0).is_err());
        for offset in [0,8,16,48]{let mut corrupt=bytes.clone();corrupt[offset]^=1;fs::write(&path,corrupt).unwrap();assert!(recover(&r.0).is_err());}
        for start in [80,112]{let mut corrupt=bytes.clone();corrupt[start..start+32].fill(0);fs::write(&path,corrupt).unwrap();assert!(recover(&r.0).is_err());}
        fs::write(&path,&bytes).unwrap();fs::remove_file(r.0.join(name(1))).unwrap();assert!(recover(&r.0).is_err());
        assert!(publish(&r.0,Head::empty(),id(3)).is_err());assert_eq!(fs::read(&path).unwrap(),bytes);
        println!("RECORD_TRUNCATIONS={} MALFORMED_CONTROLS=8",SIZE);
    }
    #[test]fn competing_writers(){
        for _ in 0..64{let r=Root::new();let expected=Head::empty();let barrier=Arc::new(Barrier::new(3));let mut threads=vec![];
            for n in [1,2]{let p=r.0.clone();let b=barrier.clone();threads.push(std::thread::spawn(move||{b.wait();publish(&p,expected,id(n))}));}
            barrier.wait();let results:Vec<_>=threads.into_iter().map(|t|t.join().unwrap().unwrap()).collect();
            assert_eq!(results.iter().filter(|x|matches!(x,Outcome::Published(_))).count(),1);
            assert_eq!(results.iter().filter(|x|**x==Outcome::AlreadyAdvanced).count(),1);
            let h=recover(&r.0).unwrap();assert_eq!(h.epoch,1);
            assert!(results.contains(&Outcome::Published(h)));
            assert_eq!(append(&r.0,h,3).epoch,2);
        }println!("JOURNAL_CONTENDED_ROUNDS=64");
    }
    #[test]fn invalid_identity_and_names_fail_closed(){
        let r=Root::new();assert!(publish(&r.0,Head::empty(),Identity::empty()).is_err());
        assert!(publish(&r.0,Head{epoch:1,identity:Identity::empty()},id(1)).is_err());
        for s in ["generation-1.record","generation-00000000000000000000.record","generation-00000000000000004097.record","unknown",".stage-x-1"]{
            fs::write(r.0.join(s),[]).unwrap();assert!(recover(&r.0).is_err());fs::remove_file(r.0.join(s)).unwrap();
        }
        assert_eq!(recover(&r.0).unwrap(),Head::empty());
    }
    #[cfg(unix)]
    #[test]fn linked_record_and_directory_rejected(){
        use std::os::unix::fs::symlink;let r=Root::new();let other=Root::new();let h=append(&r.0,Head::empty(),1);
        symlink(r.0.join(name(1)),other.0.join(name(1))).unwrap();assert!(recover(&other.0).is_err());
        let alias=other.0.join("alias");symlink(&r.0,&alias).unwrap();assert!(recover(&alias).is_err());assert_eq!(recover(&r.0).unwrap(),h);
    }
}

#[cfg(test)]
mod process_tests {
    use super::*;
    use std::process::{Command,Stdio};
    struct Root(PathBuf);
    impl Root {
        fn new()->Self { loop {
            let p=std::env::temp_dir().join(format!("atto-journal-process-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            match fs::create_dir(&p) {
                Ok(())=>return Self(p),
                Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
                Err(e)=>panic!("{e}")
            }
        }}
    }
    impl Drop for Root {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn id(n:u8)->Identity {Identity{lock:[n;32],artifact:[n+1;32]}}
    // Test-only child, deliberately exits without running destructors.
    #[test]
    fn child() {
        let Some(mode)=std::env::var_os("ATTO_JOURNAL_CHILD_TEST_MODE") else{return};
        let p=PathBuf::from(std::env::var_os("ATTO_JOURNAL_CHILD_TEST_ROOT").unwrap());
        if mode=="race-a"||mode=="race-b"{
            let n=if mode=="race-a"{1}else{2};
            let status=match publish(&p,Head::empty(),id(n)).unwrap(){
                Outcome::Published(_)=>77,Outcome::AlreadyAdvanced=>78
            };
            std::process::exit(status);
        }
        let old=recover(&p).unwrap();
        let staged=p.join(format!(".stage-{}-0",std::process::id()));
        let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&staged).unwrap();
        let bytes=record(old,id(2));
        match mode.to_str().unwrap(){
            "partial"=>f.write_all(&bytes[..17]).unwrap(),
            "complete"=>{f.write_all(&bytes).unwrap();},
            "synced"|"linked"=>{f.write_all(&bytes).unwrap();f.sync_all().unwrap();},
            _=>panic!("unknown child mode")
        }
        drop(f);
        if mode=="linked"{fs::hard_link(&staged,p.join(name(old.epoch+1))).unwrap();}
        std::process::exit(77);
    }
    fn command(p:&Path,mode:&str)->Command{
        let module=module_path!().split_once("::").unwrap().1;
        let mut c=Command::new(std::env::current_exe().unwrap());
        c.args(["--exact",&format!("{module}::child"),"--nocapture"])
         .env("ATTO_JOURNAL_CHILD_TEST_ROOT",p)
         .env("ATTO_JOURNAL_CHILD_TEST_MODE",mode)
         .stdout(Stdio::null()).stderr(Stdio::null());
        c
    }
    #[test]
    fn interrupted_process_recovery(){
        for mode in ["partial","complete","synced","linked"]{
            let r=Root::new();
            let first=match publish(&r.0,Head::empty(),id(1)).unwrap(){Outcome::Published(h)=>h,_=>panic!("no initial record")};
            assert_eq!(command(&r.0,mode).status().unwrap().code(),Some(77));
            let observed=recover(&r.0).unwrap();
            if mode=="linked"{assert_eq!(observed,Head{epoch:2,identity:id(2)});}
            else{assert_eq!(observed,first);}
            assert_eq!(fs::read_dir(&r.0).unwrap().count(),if mode=="linked"{3}else{2});
            let next=match publish(&r.0,observed,id(3)).unwrap(){Outcome::Published(h)=>h,_=>panic!("no next record")};
            assert_eq!(recover(&r.0).unwrap(),next);
        }
        println!("PROCESS_INTERRUPTION_BOUNDARIES=4");
    }
    #[test]
    fn independent_process_publishers(){
        for _ in 0..16{
            let r=Root::new();
            let mut a=command(&r.0,"race-a").spawn().unwrap();
            let mut b=command(&r.0,"race-b").spawn().unwrap();
            let mut codes=[a.wait().unwrap().code().unwrap(),b.wait().unwrap().code().unwrap()];
            codes.sort_unstable();assert_eq!(codes,[77,78]);
            let head=recover(&r.0).unwrap();
            assert_eq!(head.epoch,1);
            assert!(head.identity==id(1)||head.identity==id(2));
            assert_eq!(fs::read_dir(&r.0).unwrap().count(),1);
        }
        println!("INDEPENDENT_PROCESS_ROUNDS=16");
    }
}

/// Directory synchronization is deliberately separate from visibility.
/// A post-publication sync failure cannot undo the visible record.
#[derive(Debug)]
pub enum SyncOutcome {
    DirectorySynced(Head),
    AlreadyAdvanced,
    VisibleSyncUnconfirmed { head:Head, error:io::Error },
}
#[cfg(unix)]
fn sync_directory(p:&Path)->io::Result<()> {
    dir(p)?;
    fs::File::open(p)?.sync_all()
}
/// Sync the already-existing journal parent and directory before appending,
/// then sync the journal directory after visible publication. Assumes trusted
/// cooperating writers and existing durable ancestors. No device-cache or
/// physical power-loss guarantee. Unsupported platforms reject before writes.
#[cfg(unix)]
pub fn publish_synced(p:&Path,expected:Head,candidate:Identity)->io::Result<SyncOutcome>{
    let parent=p.parent().filter(|x|!x.as_os_str().is_empty())
        .ok_or_else(||bad("journal requires an explicit parent directory"))?;
    sync_directory(parent)?;
    sync_directory(p)?;
    publish_then_sync(p,expected,candidate,||sync_directory(p))
}
#[cfg(not(unix))]
pub fn publish_synced(_p:&Path,_expected:Head,_candidate:Identity)->io::Result<SyncOutcome>{
    Err(io::Error::new(io::ErrorKind::Unsupported,"directory synchronization not qualified on this platform"))
}
#[cfg(unix)]
fn publish_then_sync(p:&Path,expected:Head,candidate:Identity,sync:impl FnOnce()->io::Result<()>)->io::Result<SyncOutcome>{
    match publish(p,expected,candidate)? {
        Outcome::AlreadyAdvanced=>Ok(SyncOutcome::AlreadyAdvanced),
        Outcome::Published(head)=>match sync(){
            Ok(())=>Ok(SyncOutcome::DirectorySynced(head)),
            Err(error)=>Ok(SyncOutcome::VisibleSyncUnconfirmed{head,error}),
        },
    }
}

#[cfg(test)]
mod sync_tests{
    use super::*;
    struct Root(PathBuf);
    impl Root {fn new()->Self {loop{
        let p=std::env::temp_dir().join(format!("atto-journal-sync-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        match fs::create_dir(&p){
            Ok(())=>return Self(p),
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>panic!("{e}")
        }
    }}}
    impl Drop for Root{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn id(n:u8)->Identity{Identity{lock:[n;32],artifact:[n+1;32]}}
    #[cfg(unix)]
    #[test]
    fn real_directory_sync_and_stale_rejection(){
        let r=Root::new();let p=r.0.join("journal");fs::create_dir(&p).unwrap();
        let head=match publish_synced(&p,Head::empty(),id(1)).unwrap(){
            SyncOutcome::DirectorySynced(h)=>h,
            other=>panic!("unexpected result {other:?}")
        };
        assert_eq!(head.epoch,1);assert_eq!(recover(&p).unwrap(),head);
        assert!(matches!(publish_synced(&p,Head::empty(),id(2)).unwrap(),SyncOutcome::AlreadyAdvanced));
        assert_eq!(recover(&p).unwrap(),head);
        assert_eq!(fs::read_dir(&p).unwrap().count(),1);
    }
    #[cfg(unix)]
    #[test]
    fn post_link_failure_is_visible_not_rolled_back(){
        let r=Root::new();let p=r.0.join("journal");fs::create_dir(&p).unwrap();
        let expected=Head::empty();
        let result=publish_then_sync(&p,expected,id(1),||Err(io::Error::new(io::ErrorKind::Other,"injected sync failure"))).unwrap();
        let head=match result {
            SyncOutcome::VisibleSyncUnconfirmed{head,error}=>{assert_eq!(error.kind(),io::ErrorKind::Other);head},
            other=>panic!("unexpected result {other:?}")
        };
        assert_eq!(recover(&p).unwrap(),head);
        assert!(matches!(publish_then_sync(&p,expected,id(2),||panic!("stale must not sync")).unwrap(),SyncOutcome::AlreadyAdvanced));
        assert_eq!(recover(&p).unwrap(),head);
        assert_eq!(fs::read_dir(&p).unwrap().count(),1);
        let next=match publish_synced(&p,head,id(3)).unwrap(){SyncOutcome::DirectorySynced(h)=>h,other=>panic!("{other:?}")};
        assert_eq!(next.epoch,2);assert_eq!(recover(&p).unwrap(),next);
    }
    #[cfg(unix)]
    #[test]
    fn failed_preflight_never_creates_journal(){
        let r=Root::new();let p=r.0.join("missing");
        assert!(publish_synced(&p,Head::empty(),id(1)).is_err());
        assert!(!p.exists());
        fs::write(&p,b"not directory").unwrap();
        assert!(publish_synced(&p,Head::empty(),id(1)).is_err());
        assert_eq!(fs::read(&p).unwrap(),b"not directory");
    }
    #[cfg(not(unix))]
    #[test]
    fn unsupported_platform_rejects_before_publication(){
        let r=Root::new();
        assert_eq!(publish_synced(&r.0,Head::empty(),id(1)).unwrap_err().kind(),io::ErrorKind::Unsupported);
        assert_eq!(recover(&r.0).unwrap(),Head::empty());
        assert_eq!(fs::read_dir(&r.0).unwrap().count(),0);
    }
}
