//! Read-only diagnostic state classification. No launch authorization.
use std::{fmt, io};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check { NotApplicable, NotChecked, Missing, Invalid, Verified }
impl Check {
    pub fn from_result<T>(r: io::Result<T>) -> Self {
        match r { Ok(_) => Self::Verified, Err(e) if e.kind() == io::ErrorKind::NotFound => Self::Missing, Err(_) => Self::Invalid }
    }
    fn token(self) -> &'static str { match self {
        Self::NotApplicable => "not-applicable", Self::NotChecked => "not-checked", Self::Missing => "missing",
        Self::Invalid => "invalid-or-unreadable", Self::Verified => "verified",
    } }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Schema { Unknown, Metadata, Profile, Toolchain }
impl Schema { fn token(self) -> &'static str { match self {
    Self::Unknown => "unknown", Self::Metadata => "1", Self::Profile => "2", Self::Toolchain => "3",
} } }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub schema: Schema, pub manifest: Check, pub lock: Check, pub registry: Check, pub cache: Check, pub materialized: Check,
}
impl Report {
    pub fn new(manifest: Check, schema: Schema) -> Self {
        Self { schema, manifest, lock: Check::NotChecked, registry: Check::NotChecked, cache: Check::NotChecked, materialized: Check::NotChecked }
    }
    pub fn metadata_ready(self) -> bool {
        self.schema != Schema::Unknown && self.manifest == Check::Verified && self.lock == Check::Verified && self.registry == Check::Verified
    }
    pub fn data_ready(self) -> bool {
        self.schema == Schema::Toolchain && self.metadata_ready() && self.materialized == Check::Verified
    }
}
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "atto-env-doctor-v1\nschema={}\nmanifest={}\nlock={}\nregistry={}\ncache={}\nmaterialized_data={}\nmetadata_ready={}\ndata_ready={}\npublisher_authenticity=unverified\nabi_compatibility=unverified\nbackend_enforcement=unverified\ncompiler_execution=not-authorized\n",
            self.schema.token(), self.manifest.token(), self.lock.token(), self.registry.token(), self.cache.token(), self.materialized.token(), self.metadata_ready(), self.data_ready())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhaustive_status_product() {
        let checks = [Check::NotApplicable,Check::NotChecked,Check::Missing,Check::Invalid,Check::Verified];
        let mut n=0; let mut meta=0; let mut data=0;
        for schema in [Schema::Unknown,Schema::Metadata,Schema::Profile,Schema::Toolchain] {
            for manifest in checks { for lock in checks { for registry in checks { for cache in checks { for materialized in checks {
                let r=Report{schema,manifest,lock,registry,cache,materialized};
                let all_metadata=[manifest,lock,registry].iter().all(|v| *v==Check::Verified);
                assert_eq!(r.metadata_ready(), schema!=Schema::Unknown && all_metadata);
                assert_eq!(r.data_ready(), schema==Schema::Toolchain && all_metadata && materialized==Check::Verified);
                assert!(!r.data_ready() || r.metadata_ready());
                let text=r.to_string();
                assert!(text.ends_with("publisher_authenticity=unverified\nabi_compatibility=unverified\nbackend_enforcement=unverified\ncompiler_execution=not-authorized\n"));
                n+=1; meta+=usize::from(r.metadata_ready()); data+=usize::from(r.data_ready());
            }}}}}
        }
        assert_eq!((n,meta,data),(12500,75,5));
        println!("DOCTOR cases={n} metadata_ready={meta} data_ready={data}");
    }
    #[test]
    fn cache_and_materialization_are_independent() {
        let mut r=Report::new(Check::Verified,Schema::Toolchain);
        r.lock=Check::Verified;r.registry=Check::Verified;r.cache=Check::Verified;
        assert!(!r.data_ready());
        r.cache=Check::Missing;r.materialized=Check::Verified;assert!(r.data_ready());
        r.lock=Check::Invalid;assert!(!r.data_ready());
        assert_eq!(Check::from_result::<()>(Err(io::ErrorKind::PermissionDenied.into())),Check::Invalid);
        assert_eq!(Check::from_result::<()>(Err(io::ErrorKind::NotFound.into())),Check::Missing);
    }
}
