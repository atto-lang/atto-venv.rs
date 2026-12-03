//! Canonical memory stanza shared by versioned environment manifests.
//! Only requested budgets are encoded; no enforcement or resolution claim.
use super::profile::Plan;
use std::io;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid canonical memory profile")
}
fn field<'a>(lines: &mut impl Iterator<Item=&'a str>, prefix: &str) -> io::Result<&'a str> {
    lines.next().and_then(|line| line.strip_prefix(prefix)).ok_or_else(invalid)
}
pub fn render(plan: Plan) -> String {
    format!("\n[memory]\nbackend = \"{}\"\nstack_bytes = {}\ncontinuation_bytes = {}\nheap32_bytes = {}\n",
        plan.backend().name(), plan.stack(), plan.continuation(), plan.heap())
}
/// The caller may normalize CRLF before this function. No unknown fields,
/// extra lines, reordered keys, aliases, or noncanonical numbers accepted.
pub fn parse(mut lines: impl Iterator<Item=impl AsRef<str>>) -> io::Result<Plan> {
    // Bound both line count and size before interpreting the fields.
    let mut fields = Vec::with_capacity(6);
    for _ in 0..6 {
        let next = lines.next().ok_or_else(invalid)?;
        if next.as_ref().len() > 128 { return Err(invalid()); }
        fields.push(next.as_ref().to_owned());
    }
    if lines.next().is_some() { return Err(invalid()); }
    let mut fields = fields.iter().map(String::as_str);
    if fields.next() != Some("") || fields.next() != Some("[memory]") { return Err(invalid()); }
    let backend = field(&mut fields,"backend = \"")?.strip_suffix('"').ok_or_else(invalid)?;
    let stack = field(&mut fields,"stack_bytes = ")?;
    let continuation = field(&mut fields,"continuation_bytes = ")?;
    let heap = field(&mut fields,"heap32_bytes = ")?;
    Plan::parse(backend, stack, continuation, heap)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Backend, HEAP32_LIMIT};
    use std::collections::BTreeSet;
    #[test]
    fn canonical_roundtrip_and_injectivity() {
        let mut encodings=BTreeSet::new();
        let mut cases=0;
        for b in Backend::ALL { for s in [0,1,65536] { for c in [0,1,131072] { for h in [0,1,HEAP32_LIMIT] {
            let p=Plan::new(b,s,c,h).unwrap();
            let text=render(p);
            assert_eq!(parse(text.lines()).unwrap(),p);
            assert!(encodings.insert(text));
            cases+=1;
        }}}}
        assert_eq!(cases,216);
        // Pairwise injectivity follows from 216 distinct encodings in the set.
        assert_eq!(encodings.len(),216);
        println!("BINDING_ROUNDTRIP cases={cases} distinct={}",encodings.len());
    }
    #[test]
    fn malformed_stanzas_fail_closed() {
        let p=Plan::new(Backend::Llvm,1,2,3).unwrap();
        let s=render(p);
        let bad=[
            s.replace("[memory]","[other]"),
            s.replace("backend = \"llvm\"","backend = \"LLVM\""),
            s.replace("backend = \"llvm\"","backend = \"hdl\""),
            s.replace("stack_bytes = 1","stack_bytes = 01"),
            s.replace("continuation_bytes = 2","continuation_bytes = -2"),
            s.replace("heap32_bytes = 3","heap32_bytes = 4294967297"),
            s.replace("stack_bytes = 1","stack_bytes = 18446744073709551615"),
            s.replace("stack_bytes = 1\ncontinuation_bytes = 2","continuation_bytes = 2\nstack_bytes = 1"),
            s.replace("heap32_bytes = 3\n",""),
            format!("{s}heap32_bytes = 4\n"),
            format!("{s}enforcement = \"verified\"\n"),
            format!("{s}\n"),
            s.replace("stack_bytes = 1",&format!("stack_bytes = {}", "1".repeat(129))),
        ];
        for text in &bad { assert!(parse(text.lines()).is_err(),"{text:?}"); }
        println!("BINDING_NEGATIVE rejected={}",bad.len());
    }
    #[test]
    fn changing_any_field_changes_encoding() {
        let p=Plan::new(Backend::Llvm,1,2,3).unwrap();
        let original=render(p);
        for changed in [Plan::new(Backend::Forge,1,2,3).unwrap(),Plan::new(Backend::Llvm,2,2,3).unwrap(),Plan::new(Backend::Llvm,1,3,3).unwrap(),Plan::new(Backend::Llvm,1,2,4).unwrap()] {
            assert_ne!(original,render(changed));
        }
    }
}
