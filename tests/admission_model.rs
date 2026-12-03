//! Finite reference model of launch admission. Not filesystem or compiler proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Schema { Metadata, Profile, Toolchain }
#[derive(Clone, Copy, Debug)]
struct State { schema: Schema, lock: bool, marker: bool, cache: bool, absolute: bool, native: bool }
fn exec(s: State) -> bool {
    s.schema == Schema::Metadata && s.lock && s.marker && s.absolute && s.native
}
fn develop(s: State) -> bool { exec(s) }
fn preflight(s: State) -> bool {
    s.schema == Schema::Toolchain && s.lock && s.marker && s.cache
}
#[test]
fn finite_admission_contract() {
    let mut cases = 0; let mut launches = 0; let mut preflights = 0;
    for schema in [Schema::Metadata, Schema::Profile, Schema::Toolchain] {
        for bits in 0u8..32 {
            let s = State { schema, lock: bits&1 != 0, marker: bits&2 != 0,
                cache: bits&4 != 0, absolute: bits&8 != 0, native: bits&16 != 0 };
            let launch_oracle = match schema { Schema::Metadata => bits & 27 == 27, _ => false };
            let preflight_oracle = schema == Schema::Toolchain && bits & 7 == 7;
            assert_eq!(exec(s), launch_oracle);
            assert_eq!(develop(s), launch_oracle);
            assert_eq!(preflight(s), preflight_oracle);
            assert!(!(exec(s) && preflight(s)));
            cases += 1; launches += usize::from(exec(s)); preflights += usize::from(preflight(s));
        }
    }
    assert_eq!((cases, launches, preflights), (96, 2, 4));
    println!("96 cases; 2 launches; 4 preflights; disjoint admission");
}
#[test]
fn negative_controls() {
    let s = State { schema: Schema::Profile, lock: true, marker: true, cache: true, absolute: true, native: true };
    let broken = s.lock && s.marker && s.absolute && s.native;
    assert!(broken && !develop(s), "missing schema guard must be observable");
    let s = State { schema: Schema::Toolchain, cache: false, ..s };
    assert!(s.lock && s.marker && !preflight(s), "missing cache guard must be observable");
}
