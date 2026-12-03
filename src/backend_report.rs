//! Pure backend report comparison. Untrusted reports are never execution authority.
use std::{io,fmt};
const BACKENDS:[&str;8]=["rs","java","llvm","forge","wasm","net","cranelift","js"];
const HEAP_LIMIT:u64=1u64<<32;
fn invalid()->io::Error {io::Error::new(io::ErrorKind::InvalidData,"invalid backend report")}
fn token(s:&str)->bool {
    !s.is_empty() && s.len()<=128 && s.as_bytes()[0].is_ascii_alphanumeric() &&
    s.as_bytes()[s.len()-1].is_ascii_alphanumeric() &&
    s.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||matches!(b,b'-'|b'_'|b'.'|b'+'))
}
fn digest(s:&str)->bool { s.len()==64 && s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)) && s.bytes().any(|b|b!=b'0') }
fn decimal(s:&str)->io::Result<u64>{
    if s.is_empty()||s.len()>20||(s.len()>1&&s.starts_with('0'))||!s.bytes().all(|b|b.is_ascii_digit()){return Err(invalid());}
    s.parse().map_err(|_|invalid())
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub struct Budgets { stack:u64, continuation:u64, heap:u64 }
impl Budgets {
    pub fn new(stack:u64,continuation:u64,heap:u64)->io::Result<Self>{
        if heap>HEAP_LIMIT || stack.checked_add(continuation).and_then(|v|v.checked_add(heap)).is_none(){return Err(invalid());}
        Ok(Self{stack,continuation,heap})
    }
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Report {
    backend:String, lock_sha256:String, artifact_sha256:String, runtime_abi:String, memory_abi:String,
    version:String, source_commit:String, host:String, target:String,
    effective:Budgets, guest_aot:bool, guest_zero_gc:bool,
}
impl Report {
    pub fn new(backend:&str,lock:&str,artifact:&str,runtime:&str,memory:&str,version:&str,source_commit:&str,host:&str,target:&str,effective:Budgets,aot:bool,zero_gc:bool)->io::Result<Self>{
        if !BACKENDS.contains(&backend)||!digest(lock)||!digest(artifact)||!token(runtime)||!token(memory)||!token(version)||!token(host)||!token(target)||source_commit.len()!=40||!source_commit.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))||!source_commit.bytes().any(|b|b!=b'0'){return Err(invalid());}
        Ok(Self{backend:backend.into(),lock_sha256:lock.into(),artifact_sha256:artifact.into(),runtime_abi:runtime.into(),memory_abi:memory.into(),version:version.into(),source_commit:source_commit.into(),host:host.into(),target:target.into(),effective,guest_aot:aot,guest_zero_gc:zero_gc})
    }
    pub fn parse(text:&str)->io::Result<Self>{
        if text.len()>2048||!text.ends_with('\n')||text.contains('\r'){return Err(invalid());}
        let mut lines=text.lines();
        if lines.next()!=Some("atto-backend-report-v1"){return Err(invalid());}
        fn field<'a>(lines:&mut impl Iterator<Item=&'a str>,key:&str)->io::Result<&'a str>{
            lines.next().and_then(|s|s.strip_prefix(key)).ok_or_else(invalid)
        }
        fn flag(s:&str)->io::Result<bool>{match s{"true"=>Ok(true),"false"=>Ok(false),_=>Err(invalid())}}
        let backend=field(&mut lines,"backend=")?;
        let lock=field(&mut lines,"lock_sha256=")?;
        let artifact=field(&mut lines,"artifact_sha256=")?;
        let runtime=field(&mut lines,"runtime_abi=")?;
        let memory=field(&mut lines,"memory_abi=")?;
        let version=field(&mut lines,"version=")?;
        let source_commit=field(&mut lines,"source_commit=")?;
        let host=field(&mut lines,"host=")?;
        let target=field(&mut lines,"target=")?;
        let budget=Budgets::new(decimal(field(&mut lines,"effective_stack_bytes=")?)?,decimal(field(&mut lines,"effective_continuation_bytes=")?)?,decimal(field(&mut lines,"effective_heap32_bytes=")?)?)?;
        let aot=flag(field(&mut lines,"guest_aot=")?)?;
        let zero_gc=flag(field(&mut lines,"guest_zero_gc=")?)?;
        if lines.next().is_some(){return Err(invalid());}
        Self::new(backend,lock,artifact,runtime,memory,version,source_commit,host,target,budget,aot,zero_gc)
    }
}
impl fmt::Display for Report {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
        write!(f,"atto-backend-report-v1\nbackend={}\nlock_sha256={}\nartifact_sha256={}\nruntime_abi={}\nmemory_abi={}\nversion={}\nsource_commit={}\nhost={}\ntarget={}\neffective_stack_bytes={}\neffective_continuation_bytes={}\neffective_heap32_bytes={}\nguest_aot={}\nguest_zero_gc={}\n",self.backend,self.lock_sha256,self.artifact_sha256,self.runtime_abi,self.memory_abi,self.version,self.source_commit,self.host,self.target,self.effective.stack,self.effective.continuation,self.effective.heap,self.guest_aot,self.guest_zero_gc)
    }
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Match { Mismatch, MetadataMatchOnly }
/// Exact equality policy for the initial adapter profile. No silent reductions
/// or expansions of requested budgets; AOT/zero-GC are optional requirements.
/// Even a matching declaration is not a proof of behavior or authenticity.
pub fn compare(expected:&Report,actual:&Report)->Match{
    if expected.backend==actual.backend && expected.lock_sha256==actual.lock_sha256 &&
        expected.artifact_sha256==actual.artifact_sha256 && expected.runtime_abi==actual.runtime_abi &&
        expected.memory_abi==actual.memory_abi && expected.version==actual.version && expected.source_commit==actual.source_commit && expected.host==actual.host && expected.target==actual.target && expected.effective==actual.effective &&
        (!expected.guest_aot||actual.guest_aot) && (!expected.guest_zero_gc||actual.guest_zero_gc) {
        Match::MetadataMatchOnly
    }else{Match::Mismatch}
}
#[cfg(test)]
mod tests{
    use super::*;
    const L:&str="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const H:&str="bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const X:&str="cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    fn sample(b:&str)->Report{Report::new(b,L,H,"runtime-v1","ref32-v1","1.2.3","aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","x86_64-unknown-linux-gnu","wasm32-unknown-unknown",Budgets::new(64,128,HEAP_LIMIT).unwrap(),true,true).unwrap()}
    #[test]fn all_backend_reports_roundtrip_and_pairwise_separation(){
        for a in BACKENDS{let e=sample(a);assert_eq!(Report::parse(&e.to_string()).unwrap(),e);
            for b in BACKENDS{assert_eq!(compare(&e,&sample(b)),if a==b{Match::MetadataMatchOnly}else{Match::Mismatch});}
        }
        println!("BACKEND_PAIRS cases=64");
    }
    #[test]fn exhaustive_mismatch_bits_and_requirements(){
        let(mut count,mut matched)=(0,0);
        for b in BACKENDS{for bits in 0u16..16384{
            let e=sample(b);let mut a=e.clone();
            if bits&1!=0{a.backend=BACKENDS[(BACKENDS.iter().position(|x|*x==b).unwrap()+1)%8].into();}
            if bits&2!=0{a.lock_sha256=X.into();}
            if bits&4!=0{a.artifact_sha256=X.into();}
            if bits&8!=0{a.runtime_abi="runtime-v2".into();}
            if bits&16!=0{a.memory_abi="ref32-v2".into();}
            if bits&32!=0{a.effective.stack+=1;}
            if bits&64!=0{a.effective.continuation-=1;}
            if bits&128!=0{a.effective.heap-=1;}
            if bits&256!=0{a.guest_aot=false;}
            if bits&512!=0{a.guest_zero_gc=false;}
            if bits&1024!=0{a.version="1.2.4".into();}
            if bits&2048!=0{a.source_commit="bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into();}
            if bits&4096!=0{a.host="aarch64-apple-darwin".into();}
            if bits&8192!=0{a.target="wasm32-wasi".into();}
            let result=compare(&e,&a);assert_eq!(result,if bits==0{Match::MetadataMatchOnly}else{Match::Mismatch});
            count+=1;if result==Match::MetadataMatchOnly{matched+=1;}
        }}
        assert_eq!((count,matched),(131072,8));
        let mut e=sample("rs");let mut a=e.clone();a.guest_aot=false;a.guest_zero_gc=false;
        e.guest_aot=false;e.guest_zero_gc=false;assert_eq!(compare(&e,&a),Match::MetadataMatchOnly);
        println!("BACKEND_MATCH cases={count} matches={matched} rejects={}",count-matched);
    }
    #[test]fn invalid_report_rejected(){
        let r=sample("rs").to_string();
        let bad=[r.replace("backend=rs","backend=hdl"),r.replace(L,"0"),r.replace(H,&H.to_uppercase()),r.replace("runtime-v1","../x"),r.replace("effective_stack_bytes=64","effective_stack_bytes=064"),r.replace("effective_heap32_bytes=4294967296","effective_heap32_bytes=4294967297"),r.replace("effective_stack_bytes=64","effective_stack_bytes=18446744073709551615"),r.replace("guest_aot=true","guest_aot=yes"),format!("{r}authority=verified\n"),format!("{r}guest_zero_gc=true\n"),r.trim_end().into(),r.replace('\n',"\r\n"),r.replace("ref32-v1",&"a".repeat(129)),r.replace("guest_aot=true\n",""),r.replace("source_commit=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","source_commit=0000000000000000000000000000000000000000"),r.replace("host=x86_64-unknown-linux-gnu","host=../host"),r.replace("target=wasm32-unknown-unknown","target=UNKNOWN"),r.replace("version=1.2.3","version=")];
        for b in &bad{assert!(Report::parse(b).is_err(),"{b:?}");}
        println!("BACKEND_NEGATIVE rejected={}",bad.len());
    }

    #[test]
    fn all_optional_capability_products() {
        // Independent oracle: every identity field must match, and the
        // requested capability set must be a subset of the reported set.
        let (mut cases, mut accepted) = (0u32, 0u32);
        for (i, backend) in BACKENDS.iter().enumerate() {
            for mask in 0u16..4096 {
                let mut e = sample(backend);
                let mut a = e.clone();
                if mask & 1 != 0 { a.backend = BACKENDS[(i+1)%8].into(); }
                if mask & 2 != 0 { a.lock_sha256 = X.into(); }
                if mask & 4 != 0 { a.artifact_sha256 = X.into(); }
                if mask & 8 != 0 { a.runtime_abi = "runtime-v2".into(); }
                if mask & 16 != 0 { a.memory_abi = "ref32-v2".into(); }
                if mask & 32 != 0 { a.effective.stack += 1; }
                if mask & 64 != 0 { a.effective.continuation -= 1; }
                if mask & 128 != 0 { a.effective.heap -= 1; }
                if mask & 256 != 0 { a.version = "1.2.4".into(); }
                if mask & 512 != 0 { a.source_commit = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(); }
                if mask & 1024 != 0 { a.host = "aarch64-apple-darwin".into(); }
                if mask & 2048 != 0 { a.target = "wasm32-wasi".into(); }
                for requested in 0u8..4 {
                    e.guest_aot = requested & 1 != 0;
                    e.guest_zero_gc = requested & 2 != 0;
                    for reported in 0u8..4 {
                        a.guest_aot = reported & 1 != 0;
                        a.guest_zero_gc = reported & 2 != 0;
                        let should_match = mask == 0 && (requested & reported) == requested;
                        let matched = compare(&e, &a) == Match::MetadataMatchOnly;
                        assert_eq!(matched, should_match, "{backend} mask={mask} requested={requested} reported={reported}");
                        cases += 1;
                        accepted += u32::from(matched);
                    }
                }
            }
        }
        assert_eq!((cases, accepted), (524288, 72));
        println!("CAPABILITY_PRODUCT cases={cases} accepted={accepted} rejected={}", cases-accepted);
    }
}
