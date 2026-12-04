//! Property tests for the SemVer → `SemverRange` adapter (step 7).

use proptest::prelude::*;
use wolfrs_resolver::ranges_from_req;

fn valid_req() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "*",
        "1",
        "1.*",
        "1.2",
        "1.2.*",
        "1.2.3",
        "=1.2.3",
        "^1.2.3",
        "^0.2.3",
        "~1.2.3",
        ">=1.2.3",
        "<2.0.0",
        ">1.0.0",
        "<=1.5.0",
        "1.2.3, <2.0.0",
        "^1, <1.9",
        "0.0.0",
        "999.0.0",
    ])
    .prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn canonical_set_is_idempotent_and_closed(req in valid_req()) {
        let parsed = semver::VersionReq::parse(&req).expect("valid req");
        let set = ranges_from_req(&parsed);
        // Canonical equality is stable under self-intersection/union.
        prop_assert_eq!(set.intersection(&set), set.clone());
        prop_assert_eq!(set.union(&set), set.clone());
        // Contains agrees with `semver::VersionReq::matches` on sampled versions.
        for v in ["0.0.0", "0.0.3", "0.1.0", "0.2.3", "0.2.9", "1.0.0", "1.2.3", "1.2.4", "1.3.0", "2.0.0", "9.9.9"] {
            let version = semver::Version::parse(v).expect("valid version");
            prop_assert_eq!(set.contains(&version), parsed.matches(&version), "req={} v={}", req, v);
        }
    }
}
