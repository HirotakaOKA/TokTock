use super::format;

#[test]
fn si_uses_exact_counts_through_one_million_and_fixed_precision_above() {
    for (n, mode, places, expected) in [
        (0, "si", 2, "0"),
        (999_999, "si", 2, "999999"),
        (1_000_000, "si", 2, "1000000"),
        (1_000_001, "si", 2, "1.00M"),
        (1_000_001, "auto", 2, "1.00M"),
        (1_125_000, "si", 2, "1.13M"),
        (999_994_999, "si", 2, "999.99M"),
        (999_995_000, "si", 2, "1.00G"),
        (2_400_000, "si", 0, "2M"),
        (1_012_345, "si", 6, "1.012345M"),
        (u64::MAX, "si", 2, "18.45E"),
    ] {
        assert_eq!(format(i128::from(n), mode, places), expected, "{n} {mode}");
    }
    assert_eq!(format(-1_250_000, "si", 2), "-1.25M");
}

#[test]
fn scientific_carries_across_exponents_and_legacy_units_are_accepted() {
    for (n, mode, expected) in [
        (1_000_000, "scientific", "1000000"),
        (1_234_567, "scientific", "1.23e6"),
        (9_995_000, "scientific", "1.00e7"),
        (1_234_567, "exact", "1234567"),
        (1_234, "k", "1.23K"),
        (1_234_000, "m", "1.23M"),
    ] {
        assert_eq!(format(n, mode, 2), expected);
    }
}
