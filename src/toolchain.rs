//! Canonical requested toolchain identity. Not authenticity or ABI attestation.
use std::io;
fn invalid() -> io::Error { io::Error::new(io::ErrorKind::InvalidInput,"invalid canonical toolchain pin") }
fn hex(s:&str,n:usize)->bool {
    s.len()==n && s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)) && s.bytes().any(|b|b!=b'0')
}
fn token(s:&str)->bool {
    let b=s.as_bytes();
    !b.is_empty() && b.len()<=128 && b[0].is_ascii_alphanumeric() && b[b.len()-1].is_ascii_alphanumeric()
        && b.iter().all(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||matches!(c,b'-'|b'_'|b'.'|b'+'))
}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Pin {
    version:String, source_commit:String, sha256:String, host:String, target:String, runtime_abi:String, memory_abi:String,
}
impl Pin {
    pub fn new(version:&str,source_commit:&str,sha256:&str,host:&str,target:&str,runtime_abi:&str,memory_abi:&str)->io::Result<Self> {
        if !hex(source_commit,40)||!hex(sha256,64)||[version,host,target,runtime_abi,memory_abi].iter().any(|v|!token(v)) { return Err(invalid()); }
        Ok(Self{version:version.into(),source_commit:source_commit.into(),sha256:sha256.into(),host:host.into(),target:target.into(),runtime_abi:runtime_abi.into(),memory_abi:memory_abi.into()})
    }
    pub fn digest(&self)->&str { &self.sha256 }
    pub fn version(&self)->&str { &self.version }
    pub fn source_commit(&self)->&str { &self.source_commit }
    pub fn host(&self)->&str { &self.host }
    pub fn target(&self)->&str { &self.target }
    pub fn runtime_abi(&self)->&str { &self.runtime_abi }
    pub fn memory_abi(&self)->&str { &self.memory_abi }
    pub fn render(&self)->String {
        format!("\n[toolchain]\nversion = \"{}\"\nsource_commit = \"{}\"\nsha256 = \"{}\"\nhost = \"{}\"\ntarget = \"{}\"\nruntime_abi = \"{}\"\nmemory_abi = \"{}\"\n",self.version,self.source_commit,self.sha256,self.host,self.target,self.runtime_abi,self.memory_abi)
    }
    pub fn snapshot(&self)->String {
        format!("atto-toolchain-pin-v1\nversion={}\nsource_commit={}\nsha256={}\nhost={}\ntarget={}\nruntime_abi={}\nmemory_abi={}\nauthenticity=unverified\ncompatibility=unverified\n",self.version,self.source_commit,self.sha256,self.host,self.target,self.runtime_abi,self.memory_abi)
    }
    pub fn parse<'a>(mut lines:impl Iterator<Item=&'a str>)->io::Result<Self> {
        if lines.next()!=Some("") || lines.next()!=Some("[toolchain]") { return Err(invalid()); }
        fn field<'a>(lines:&mut impl Iterator<Item=&'a str>, prefix:&str)->io::Result<&'a str> {
            lines.next().filter(|s|s.len()<=160).and_then(|s|s.strip_prefix(prefix)).and_then(|s|s.strip_suffix('"')).ok_or_else(invalid)
        }
        let pin=Self::new(field(&mut lines,"version = \"")?,field(&mut lines,"source_commit = \"")?,field(&mut lines,"sha256 = \"")?,field(&mut lines,"host = \"")?,field(&mut lines,"target = \"")?,field(&mut lines,"runtime_abi = \"")?,field(&mut lines,"memory_abi = \"")?)?;
        if lines.next().is_some() { return Err(invalid()); }
        Ok(pin)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    const A:&str="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B:&str="bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const H:&str="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const I:&str="e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    fn pin()->Pin { Pin::new("1.2.3",A,H,"x86_64-unknown-linux-gnu","wasm32-unknown-unknown","runtime-v1","ref32-v1").unwrap() }
    #[test]
    fn finite_product_roundtrip_and_injective_encodings() {
        let mut manifest=BTreeSet::new();let mut lock=BTreeSet::new();
        for v in ["1.2.3","1.2.4"] { for s in [A,B] { for h in [H,I] { for host in ["x86_64-unknown-linux-gnu","aarch64-apple-darwin"] { for target in ["wasm32-unknown-unknown","x86_64-unknown-linux-gnu"] { for abi in ["runtime-v1","runtime-v2"] { for mem in ["ref32-v1","ref32-v2"] {
            let p=Pin::new(v,s,h,host,target,abi,mem).unwrap();
            let r=p.render();assert_eq!(Pin::parse(r.lines()).unwrap(),p);assert!(manifest.insert(r));assert!(lock.insert(p.snapshot()));
        }}}}}}}
        assert_eq!(manifest.len(),128);assert_eq!(lock.len(),128);
        println!("PIN_PRODUCT cases=128 distinct_manifests=128 distinct_locks=128");
    }
    #[test]
    fn invalid_inputs_and_false_claims() {
        let r=pin().render();
        let negatives=[r.replace(A,&"0".repeat(40)),r.replace(H,&"0".repeat(64)),r.replace(H,&H.to_uppercase()),r.replace(A,"abcd"),r.replace(H,"../bad"),r.replace("1.2.3","1.2.3\n"),r.replace("runtime-v1","../runtime"),r.replace("ref32-v1","REF32"),r.replace("[toolchain]","[other]"),r.replace("host = ","target = "),r.replace("version = \"1.2.3\"\n",""),format!("{r}authenticity = \"verified\"\n"),format!("{r}sha256 = \"{H}\"\n"),r.replace("1.2.3",&"a".repeat(129))];
        for n in &negatives {assert!(Pin::parse(n.lines()).is_err(),"{n:?}");}
        println!("PIN_NEGATIVE rejected={}",negatives.len());
        assert!(pin().snapshot().ends_with("authenticity=unverified\ncompatibility=unverified\n"));
    }
    #[test]
    fn independent_field_changes_invalidate_snapshot() {
        let base=pin();let fields=["1.2.3",A,H,"x86_64-unknown-linux-gnu","wasm32-unknown-unknown","runtime-v1","ref32-v1"];
        let replacements=["1.2.4",B,I,"aarch64-apple-darwin","wasm32-wasi","runtime-v2","ref32-v2"];
        for i in 0..7 {
            let mut f=fields;f[i]=replacements[i];
            let p=Pin::new(f[0],f[1],f[2],f[3],f[4],f[5],f[6]).unwrap();
            assert_ne!(p.snapshot(),base.snapshot());
        }
        assert_eq!(base.digest(),H);
        println!("PIN_DRIFT fields=7/7");
    }
}
