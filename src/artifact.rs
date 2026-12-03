//! Local digest-addressed data store, not an executable installer.
//! Trust the project directory and filesystem writers. No authenticity,
//! hostile concurrent writer protection, or power-loss durability claim.
use sha2::{Digest, Sha256};
use std::{fs, io::{self, Read, Write}, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}};

const MAX: u64 = 1 << 30;
static NEXT: AtomicU64 = AtomicU64::new(0);
fn invalid(s: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, s) }
fn digest_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn link(m: &fs::Metadata) -> bool {
    #[cfg(windows)] { use std::os::windows::fs::MetadataExt; m.file_attributes() & 0x400 != 0 || m.file_type().is_symlink() }
    #[cfg(not(windows))] { m.file_type().is_symlink() }
}
fn directory(p: &Path, create: bool) -> io::Result<()> {
    if create {
        match fs::create_dir(p) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    let m=fs::symlink_metadata(p)?;
    if !m.is_dir() || link(&m) { return Err(invalid("expected real directory")); }
    Ok(())
}
fn store(root: &Path, create: bool) -> io::Result<PathBuf> {
    directory(root,false)?;
    let mut p=root.to_owned();
    for component in [".atto","store","sha256"] { p.push(component); directory(&p,create)?; }
    Ok(p)
}
fn open_regular(p: &Path) -> io::Result<fs::File> {
    let m=fs::symlink_metadata(p)?;
    if !m.is_file() || link(&m) || m.len()>MAX { return Err(invalid("expected bounded regular artifact")); }
    fs::File::open(p)
}
fn copy_hash(mut input: impl Read, mut output: impl Write, cap:u64) -> io::Result<String> {
    let mut h=Sha256::new();
    let mut buf=[0u8;16384];
    let mut size=0u64;
    loop {
        let n=match input.read(&mut buf) { Err(e) if e.kind()==io::ErrorKind::Interrupted => continue, r=>r? };
        if n==0 { break; }
        size=size.checked_add(n as u64).filter(|n| *n<=cap).ok_or_else(|| invalid("artifact size limit exceeded"))?;
        h.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    Ok(format!("{:x}",h.finalize()))
}
fn verify_path(path:&Path, expected:&str)->io::Result<()> {
    if copy_hash(open_regular(path)?,io::sink(),MAX)? != expected { return Err(invalid("artifact SHA-256 mismatch")); }
    Ok(())
}
/// Verify an existing blob, without creating directories or trusting its filename.
pub fn verify(root:&Path, expected:&str)->io::Result<()> {
    if !digest_ok(expected) { return Err(invalid("expected lowercase SHA-256 hex")); }
    verify_path(&store(root,false)?.join(expected),expected)
}
struct Temp(PathBuf);
impl Drop for Temp { fn drop(&mut self) { let _=fs::remove_file(&self.0); } }
/// Copy verified bytes from a local file. Only completed, synchronized bytes
/// are published with no replacement. A valid preexisting blob is reused.
/// Does not set executable permissions or authenticate the expected digest.
pub fn import(root:&Path, expected:&str, source:&Path)->io::Result<()> {
    if !digest_ok(expected) { return Err(invalid("expected lowercase SHA-256 hex")); }
    let input=open_regular(source)?;
    let dir=store(root,true)?;
    let dest=dir.join(expected);
    // Always validate the supplied source, even when the object already exists.
    let mut staged=None;
    for _ in 0..128 {
        let p=dir.join(format!(".stage-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f)=>{staged=Some((Temp(p),f));break;}
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e),
        }
    }
    let (temp,mut file)=staged.ok_or_else(|| invalid("staging attempts exhausted"))?;
    let result=copy_hash(input,&mut file,MAX).and_then(|actual| {
        if actual!=expected { return Err(invalid("artifact SHA-256 mismatch")); }
        file.sync_all()
    });
    drop(file);
    result?;
    match fs::hard_link(&temp.0,&dest) {
        Ok(())=>Ok(()),
        Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>verify_path(&dest,expected),
        Err(e)=>Err(e),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const ABC:&str="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const EMPTY:&str="e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    struct Root(PathBuf);
    impl Root { fn new()->Self { loop {
        let p=std::env::temp_dir().join(format!("atto-artifact-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        match fs::create_dir(&p) { Ok(())=>return Self(p), Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue, Err(e)=>panic!("{e}") }
    } } }
    impl Drop for Root { fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); } }
    #[test] fn known_vectors_and_size_limit() {
        assert_eq!(copy_hash(&b"abc"[..],io::sink(),3).unwrap(),ABC);
        assert_eq!(copy_hash(&b""[..],io::sink(),0).unwrap(),EMPTY);
        assert!(copy_hash(&b"abc"[..],io::sink(),2).is_err());
        let data=vec![b'a';1_000_000];
        assert_eq!(copy_hash(&data[..],io::sink(),1_000_000).unwrap(),"cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }
    #[test] fn read_only_verify_and_digest_validation() {
        let r=Root::new();
        assert!(verify(&r.0,ABC).is_err());
        for bad in ["", "../x", &"A".repeat(64), &"a".repeat(63), &"g".repeat(64)] {
            assert!(verify(&r.0,bad).is_err());
            assert!(import(&r.0,bad,&r.0.join("missing")).is_err());
        }
        assert_eq!(fs::read_dir(&r.0).unwrap().count(),0);
    }
    #[test] fn install_repeat_and_corruption() {
        let r=Root::new(); let src=r.0.join("input"); fs::write(&src,b"abc").unwrap();
        import(&r.0,ABC,&src).unwrap(); verify(&r.0,ABC).unwrap(); import(&r.0,ABC,&src).unwrap();
        let dir=store(&r.0,false).unwrap(); assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
        fs::write(dir.join(ABC),b"tampered").unwrap();
        assert!(verify(&r.0,ABC).is_err()); assert!(import(&r.0,ABC,&src).is_err());
        assert_eq!(fs::read(dir.join(ABC)).unwrap(),b"tampered");
    }
    #[test] fn mismatch_never_publishes_even_with_existing_blob() {
        let r=Root::new();let src=r.0.join("input");fs::write(&src,b"bad").unwrap();
        assert!(import(&r.0,ABC,&src).is_err());
        let d=store(&r.0,false).unwrap(); assert_eq!(fs::read_dir(&d).unwrap().count(),0);
        fs::write(&src,b"abc").unwrap(); import(&r.0,ABC,&src).unwrap();
        fs::write(&src,b"bad").unwrap(); assert!(import(&r.0,ABC,&src).is_err());
        verify(&r.0,ABC).unwrap(); assert_eq!(fs::read_dir(&d).unwrap().count(),1);
    }
    #[test] fn concurrent_identical_imports_converge() {
        let r=Root::new();let src=r.0.join("input");fs::write(&src,b"abc").unwrap();
        let jobs:Vec<_>=(0..16).map(|_| {let p=r.0.clone();let s=src.clone();std::thread::spawn(move||import(&p,ABC,&s))}).collect();
        for j in jobs {j.join().unwrap().unwrap();}
        verify(&r.0,ABC).unwrap(); assert_eq!(fs::read_dir(store(&r.0,false).unwrap()).unwrap().count(),1);
    }
    #[cfg(unix)]
    #[test] fn linked_source_destination_and_directory_rejected() {
        use std::os::unix::fs::symlink;
        let r=Root::new();let src=r.0.join("input");fs::write(&src,b"abc").unwrap();
        let alias=r.0.join("alias");symlink(&src,&alias).unwrap();assert!(import(&r.0,ABC,&alias).is_err());
        let d=store(&r.0,true).unwrap();symlink(&src,d.join(ABC)).unwrap();
        assert!(verify(&r.0,ABC).is_err());assert!(import(&r.0,ABC,&src).is_err());assert_eq!(fs::read(&src).unwrap(),b"abc");
        let other=Root::new();symlink(&d,other.0.join(".atto")).unwrap();
        assert!(import(&other.0,ABC,&src).is_err());
    }
}
