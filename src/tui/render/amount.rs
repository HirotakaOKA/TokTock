pub(super) fn format(n: i128, units: &str, places: u8) -> String {
    let (base, suffix) = match units {
        "exact" => return n.to_string(),
        "k" => (1000., "K"),
        "m" => (1_000_000., "M"),
        _ => return scaled(n, units == "scientific", places.min(6)),
    };
    let value = n as f64 / base;
    let decimals = if value >= 1000. {
        0
    } else if value >= 100. {
        1
    } else {
        2
    };
    let text = format!("{value:.decimals$}");
    let value = if decimals > 0 {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if value == "0" && n > 0 {
        format!("<0.01{suffix}")
    } else {
        format!("{value}{suffix}")
    }
}

fn scaled(n: i128, scientific: bool, places: u8) -> String {
    let magnitude = n.unsigned_abs();
    if magnitude <= 1_000_000 {
        return n.to_string();
    }
    let scale = 10u128.pow(u32::from(places));
    let suffixes = ["M", "G", "T", "P", "E"];
    let mut exponent = if scientific {
        magnitude.ilog10()
    } else {
        (magnitude.ilog10() / 3).clamp(2, 6) * 3
    };
    let step = if scientific { 1 } else { 3 };
    let mut divisor = 10u128.pow(exponent);
    let mut rounded = (magnitude * scale + divisor / 2) / divisor;
    if rounded >= 10u128.pow(step) * scale && (scientific || exponent < 18) {
        exponent += step;
        divisor *= 10u128.pow(step);
        rounded = (magnitude * scale + divisor / 2) / divisor;
    }
    let sign = if n < 0 { "-" } else { "" };
    let fraction = if places == 0 {
        String::new()
    } else {
        format!(".{:0width$}", rounded % scale, width = usize::from(places))
    };
    let suffix = if scientific {
        format!("e{exponent}")
    } else {
        suffixes[(exponent / 3 - 2) as usize].into()
    };
    format!("{sign}{}{fraction}{suffix}", rounded / scale)
}

#[cfg(test)]
mod tests;
