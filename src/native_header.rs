//! Bounded native header compatibility diagnostic. Not a loader, executable
//! validation, authenticity check, ABI check or authorization to execute.
use std::io;
pub const PREFIX_LIMIT:usize=65536;
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Os { Linux, Macos, Windows }
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Arch { X86_64, Aarch64 }
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Host { pub os:Os, pub arch:Arch }
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"unsupported or incomplete native executable header")}
fn u16_at(b:&[u8],i:usize)->io::Result<u16>{let end=i.checked_add(2).ok_or_else(invalid)?;Ok(u16::from_le_bytes(b.get(i..end).ok_or_else(invalid)?.try_into().map_err(|_|invalid())?))}
fn u32_at(b:&[u8],i:usize)->io::Result<u32>{let end=i.checked_add(4).ok_or_else(invalid)?;Ok(u32::from_le_bytes(b.get(i..end).ok_or_else(invalid)?.try_into().map_err(|_|invalid())?))}
pub fn declared_host(s:&str)->io::Result<Host>{
    let (arch,rest)=s.split_once('-').ok_or_else(invalid)?;
    let arch=match arch{"x86_64"=>Arch::X86_64,"aarch64"=>Arch::Aarch64,_=>return Err(invalid())};
    let os=match rest{"unknown-linux-gnu"|"unknown-linux-musl"=>Os::Linux,"apple-darwin"=>Os::Macos,"pc-windows-msvc"|"pc-windows-gnu"=>Os::Windows,_=>return Err(invalid())};
    Ok(Host{os,arch})
}
pub fn current_host()->io::Result<Host>{
    let os=match std::env::consts::OS{"linux"=>Os::Linux,"macos"=>Os::Macos,"windows"=>Os::Windows,_=>return Err(invalid())};
    let arch=match std::env::consts::ARCH{"x86_64"=>Arch::X86_64,"aarch64"=>Arch::Aarch64,_=>return Err(invalid())};
    Ok(Host{os,arch})
}
/// Recognize only little-endian, thin, 64-bit native candidate headers.
pub fn classify(prefix:&[u8])->io::Result<Host>{
    let b=&prefix[..prefix.len().min(PREFIX_LIMIT)];
    if b.starts_with(b"\x7fELF"){
        if b.len()<64||b[4..7]!=[2,1,1]||u32_at(b,20)?!=1||u16_at(b,52)?!=64||!matches!(u16_at(b,16)?,2|3){return Err(invalid());}
        let arch=match u16_at(b,18)?{62=>Arch::X86_64,183=>Arch::Aarch64,_=>return Err(invalid())};
        // ELF alone cannot establish the actual OS or distinguish PIE from a
        // shared library. Linux is a format-family candidate, not attestation.
        return Ok(Host{os:Os::Linux,arch});
    }
    if b.starts_with(b"MZ"){
        if b.len()<64{return Err(invalid());}
        let p=usize::try_from(u32_at(b,60)?).map_err(|_|invalid())?;
        if p<64||p.checked_add(26).filter(|&n|n<=b.len()).is_none()||b.get(p..p+4)!=Some(b"PE\0\0"){return Err(invalid());}
        let arch=match u16_at(b,p+4)?{0x8664=>Arch::X86_64,0xaa64=>Arch::Aarch64,_=>return Err(invalid())};
        let optional=u16_at(b,p+20)? as usize;
        let flags=u16_at(b,p+22)?;
        if optional<112||p.checked_add(24).and_then(|n|n.checked_add(optional)).filter(|&n|n<=b.len()).is_none()||flags&2==0||flags&0x2000!=0||u16_at(b,p+24)?!=0x20b{return Err(invalid());}
        return Ok(Host{os:Os::Windows,arch});
    }
    if b.starts_with(&[0xcf,0xfa,0xed,0xfe]){
        if b.len()<32||u32_at(b,12)?!=2{return Err(invalid());}
        let arch=match u32_at(b,4)?{0x01000007=>Arch::X86_64,0x0100000c=>Arch::Aarch64,_=>return Err(invalid())};
        return Ok(Host{os:Os::Macos,arch});
    }
    Err(invalid())
}
pub fn compare(prefix:&[u8],declared:&str,local:Host)->io::Result<()>{
    let requested=declared_host(declared)?;
    if requested!=local||classify(prefix)?!=requested{return Err(invalid());}
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    fn put16(b:&mut[u8],i:usize,v:u16){b[i..i+2].copy_from_slice(&v.to_le_bytes());}
    fn put32(b:&mut[u8],i:usize,v:u32){b[i..i+4].copy_from_slice(&v.to_le_bytes());}
    fn fixture(h:Host)->Vec<u8>{
        match h.os{
            Os::Linux=>{let mut b=vec![0;64];b[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");put16(&mut b,16,3);put16(&mut b,18,if h.arch==Arch::X86_64{62}else{183});put32(&mut b,20,1);put16(&mut b,52,64);b},
            Os::Macos=>{let mut b=vec![0;32];b[..4].copy_from_slice(&[0xcf,0xfa,0xed,0xfe]);put32(&mut b,4,if h.arch==Arch::X86_64{0x01000007}else{0x0100000c});put32(&mut b,12,2);b},
            Os::Windows=>{let mut b=vec![0;200];b[..2].copy_from_slice(b"MZ");put32(&mut b,60,64);b[64..68].copy_from_slice(b"PE\0\0");put16(&mut b,68,if h.arch==Arch::X86_64{0x8664}else{0xaa64});put16(&mut b,84,112);put16(&mut b,86,2);put16(&mut b,88,0x20b);b},
        }
    }
    const HOSTS:[&str;6]=["x86_64-unknown-linux-gnu","aarch64-unknown-linux-gnu","x86_64-apple-darwin","aarch64-apple-darwin","x86_64-pc-windows-msvc","aarch64-pc-windows-msvc"];
    #[test]fn product_and_truncation(){
        let(mut cases,mut matches,mut short)=(0,0,0);
        for a in HOSTS{let h=declared_host(a).unwrap();let b=fixture(h);assert_eq!(classify(&b).unwrap(),h);
            for n in 0..b.len(){assert!(classify(&b[..n]).is_err(),"{a} {n}");short+=1;}
            for request in HOSTS{for local in HOSTS{
                let got=compare(&b,request,declared_host(local).unwrap()).is_ok();
                assert_eq!(got,a==request&&request==local);cases+=1;if got{matches+=1;}
            }}
        }
        assert_eq!((cases,matches,short),(216,6,592));
        println!("HEADER_PRODUCT cases={cases} matches={matches} truncations={short}");
    }
    #[test]fn malformed_headers(){
        let mut elf=fixture(declared_host(HOSTS[0]).unwrap());
        elf[5]=2;assert!(classify(&elf).is_err());elf[5]=1;put16(&mut elf,16,1);assert!(classify(&elf).is_err());
        let mut pe=fixture(declared_host(HOSTS[4]).unwrap());
        put32(&mut pe,60,u32::MAX);assert!(classify(&pe).is_err());put32(&mut pe,60,64);put16(&mut pe,86,0x2002);assert!(classify(&pe).is_err());
        let mut macho=fixture(declared_host(HOSTS[2]).unwrap());put32(&mut macho,12,6);assert!(classify(&macho).is_err());
        for invalid in ["wasm32-unknown-unknown","x86_64-unknown-freebsd","host","X86_64-unknown-linux-gnu"]{assert!(declared_host(invalid).is_err());}
        assert!(classify(b"\0asm\x01\0\0\0").is_err());assert!(classify(b"#!/bin/sh\n").is_err());
        println!("HEADER_NEGATIVE controls=11/11");
    }
    #[test]fn running_test_binary_matches_local_architecture(){
        use std::io::Read;
        let mut b=Vec::new();std::fs::File::open(std::env::current_exe().unwrap()).unwrap().take(PREFIX_LIMIT as u64).read_to_end(&mut b).unwrap();
        assert_eq!(classify(&b).unwrap(),current_host().unwrap());
        println!("HEADER_NATIVE current={:?}",current_host().unwrap());
    }
}
