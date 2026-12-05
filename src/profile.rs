//! Backend-neutral memory budget plan; does not configure or certify a compiler.
use std::{fmt, io};

pub const HEAP32_LIMIT: u64 = 1u64 << 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Backend { Rs, Java, Llvm, Forge, Wasm, Net, Cranelift, Js }
impl Backend {
    pub const ALL: [Self; 8] = [Self::Rs, Self::Java, Self::Llvm, Self::Forge, Self::Wasm, Self::Net, Self::Cranelift, Self::Js];
    pub fn name(self) -> &'static str {
        match self { Self::Rs => "rs", Self::Java => "java", Self::Llvm => "llvm", Self::Forge => "forge", Self::Wasm => "wasm", Self::Net => "net", Self::Cranelift => "cranelift", Self::Js => "js" }
    }
    pub fn parse(s: &str) -> io::Result<Self> {
        Self::ALL.into_iter().find(|b| b.name() == s).ok_or_else(|| invalid("unsupported backend name"))
    }
}
fn invalid(message: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message) }

fn bytes(s: &str) -> io::Result<u64> {
    if s.is_empty() || s.len() > 20 || (s.len() > 1 && s.starts_with('0')) || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("byte budget must be canonical unsigned decimal"));
    }
    s.parse().map_err(|_| invalid("byte budget exceeds u64"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Plan { backend: Backend, stack: u64, continuation: u64, heap: u64, total: u64 }
impl Plan {
    pub fn new(backend: Backend, stack: u64, continuation: u64, heap: u64) -> io::Result<Self> {
        if heap > HEAP32_LIMIT { return Err(invalid("logical heap budget exceeds 32-bit address space")); }
        let total = stack.checked_add(continuation).and_then(|sum| sum.checked_add(heap)).ok_or_else(|| invalid("aggregate budget exceeds u64"))?;
        Ok(Self { backend, stack, continuation, heap, total })
    }
    pub fn parse(backend: &str, stack: &str, continuation: &str, heap: &str) -> io::Result<Self> {
        Self::new(Backend::parse(backend)?, bytes(stack)?, bytes(continuation)?, bytes(heap)?)
    }
    pub fn total(self) -> u64 { self.total }
    pub fn backend(self) -> Backend { self.backend }
    pub fn stack(self) -> u64 { self.stack }
    pub fn continuation(self) -> u64 { self.continuation }
    pub fn heap(self) -> u64 { self.heap }
}
impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "atto-memory-plan-v1\nbackend={}\nstack_bytes={}\ncontinuation_bytes={}\nheap32_bytes={}\ntotal_bytes={}\nresolution=unmaterialized\nenforcement=unverified\n",
            self.backend.name(), self.stack, self.continuation, self.heap, self.total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_backends_have_distinct_canonical_plans() {
        let mut distinct = std::collections::BTreeSet::new();
        for b in Backend::ALL {
            let p = Plan::parse(b.name(), "1", "2", "3").unwrap();
            assert_eq!(p.total(), 6);
            assert_eq!(p.to_string(), format!("atto-memory-plan-v1\nbackend={}\nstack_bytes=1\ncontinuation_bytes=2\nheap32_bytes=3\ntotal_bytes=6\nresolution=unmaterialized\nenforcement=unverified\n", b.name()));
            assert!(distinct.insert(p.to_string()));
        }
        assert_eq!(distinct.len(), 8);
        for s in ["", "hdl", "native", "LLVM", "rs ", "../rs"] { assert!(Backend::parse(s).is_err()); }
    }
    #[test]
    fn canonical_decimal_rejects_ambiguity_and_overflow() {
        for s in ["", "00", "01", "-1", "+1", "1.0", " 1", "1 ", "1\n", "0x1", "1_000", "18446744073709551616", "１２"] {
            assert!(Plan::parse("rs", s, "0", "0").is_err(), "{s:?}");
            assert!(Plan::parse("rs", "0", s, "0").is_err(), "{s:?}");
            assert!(Plan::parse("rs", "0", "0", s).is_err(), "{s:?}");
        }
        assert_eq!(Plan::parse("rs", "18446744073709551615", "0", "0").unwrap().total(), u64::MAX);
        assert_eq!(Plan::parse("rs", "0", "0", "4294967296").unwrap().total(), HEAP32_LIMIT);
    }
    #[test]
    fn exhaustive_boundary_product_matches_widened_oracle() {
        let edges = [0,1,2,HEAP32_LIMIT-1,HEAP32_LIMIT,HEAP32_LIMIT+1,u64::MAX-HEAP32_LIMIT,u64::MAX-1,u64::MAX];
        let (mut cases, mut accepted, mut rejected) = (0,0,0);
        for b in Backend::ALL { for s in edges { for c in edges { for h in edges {
            cases += 1;
            let total = s as u128 + c as u128 + h as u128;
            let expected = h <= HEAP32_LIMIT && total <= u64::MAX as u128;
            let result = Plan::new(b,s,c,h);
            assert_eq!(result.is_ok(),expected,"{b:?} {s} {c} {h}");
            match result {
                Ok(p) => { accepted+=1; assert_eq!(p.total() as u128,total); }
                Err(_) => rejected+=1,
            }
        }}}}
        assert_eq!(cases, 5832);
        assert!(accepted>0 && rejected>0);
        println!("PLAN_BOUNDARY cases={cases} accepted={accepted} rejected={rejected}");
    }
    #[test]
    fn negative_controls_detect_wrapping_and_heap_overflow() {
        assert_eq!(u64::MAX.wrapping_add(1),0);
        assert!(Plan::new(Backend::Rs,u64::MAX,1,0).is_err());
        assert!(Plan::new(Backend::Rs,0,0,HEAP32_LIMIT+1).is_err());
        assert!(Plan::new(Backend::Rs,0,0,HEAP32_LIMIT).is_ok());
        println!("PLAN_NEGATIVE controls=2/2");
    }
}
