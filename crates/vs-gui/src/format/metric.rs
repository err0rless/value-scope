//! The figures that stocks are found by: how they are shown, and what somebody types.

use vs_core::{Decimal, Metric, MetricGroup, Range, Unit, is_english, tr, trf};

use super::{UNKNOWN, grouped, growth, percent, percent_of, plain, sign, times, with_unit};

const HUNDRED_MILLION: i64 = 100_000_000;
const BILLION: i64 = 1_000_000_000;
const TRILLION: i64 = 1_000_000_000_000;

/// A sum in won with two units where one alone would say too little, in steps of so many won.
fn won(value: Decimal, step: Decimal) -> String {
    if is_english() {
        return format!("{}₩{}", sign(value, 0), with_unit(value));
    }
    let trillion = Decimal::from(TRILLION);
    let size = value.abs();
    if size < trillion || size >= Decimal::from(10_000) * trillion {
        return format!("{}{}", sign(value, 0), with_unit(size));
    }
    let size = (size / step).round() * step;
    let whole = (size / trillion).floor();
    let rest = (size - whole * trillion) / Decimal::from(HUNDRED_MILLION);
    let whole = format!("{}{}조", sign(value, 0), grouped(whole, 0, false));
    match rest.is_zero() {
        true => whole,
        false => format!("{whole} {}억", grouped(rest, 0, false)),
    }
}

/// What a company is worth, in a column of such sums: `1조 2,300억`, `523조`.
fn worth(value: Decimal) -> String {
    let digits = match value.abs() >= Decimal::from(100 * TRILLION) {
        true => TRILLION,
        false => 100 * HUNDRED_MILLION,
    };
    won(value, digits.into())
}

/// Some values are beyond everything that can be written exactly. Those don't have to be.
fn decimal(value: f64) -> Decimal {
    const MOST: f64 = 1e27;
    Decimal::from_f64_retain(value.clamp(-MOST, MOST)).unwrap_or_default()
}

/// A figure of a company. What it has grown by has a sign.
pub fn value(metric: Metric, value: Option<f64>) -> String {
    let Some(value) = value.map(decimal) else {
        return UNKNOWN.into();
    };
    match metric.unit() {
        Unit::Won => worth(value),
        Unit::Times => times(value),
        Unit::Percent if metric.group() == MetricGroup::Growth => growth(value),
        Unit::Percent => percent(value),
    }
}

/// What a figure has to reach, with all that was typed: `12배`, `7.5%`, `1조 2,345억원`.
pub fn limit(metric: Metric, value: f64) -> String {
    let value = decimal(value);
    match metric.unit() {
        Unit::Won if is_english() => {
            // Exactly what was typed.
            let (unit, name) = match value.abs() >= Decimal::from(TRILLION) {
                true => (TRILLION, "T"),
                false => (BILLION, "B"),
            };
            format!(
                "{}₩{}{name}",
                sign(value, 0),
                plain(value.abs() / Decimal::from(unit))
            )
        }
        Unit::Won => won(value, HUNDRED_MILLION.into()) + "원",
        Unit::Times => plain(value) + tr!("배"),
        Unit::Percent => plain(percent_of(value)) + "%",
    }
}

/// `12배 이하`, `10% 이상`, `3%–10%`.
pub fn range(metric: Metric, range: Range) -> String {
    let limit = |value| limit(metric, value);
    match (range.least, range.most) {
        (None, None) => tr!("제한 없음").into(),
        (Some(least), None) => trf!("{} 이상", limit(least)),
        (None, Some(most)) => trf!("{} 이하", limit(most)),
        (Some(least), Some(most)) => format!("{}–{}", limit(least), limit(most)),
    }
}

/// What stands behind a number that is typed.
pub fn unit(metric: Metric) -> &'static str {
    match metric.unit() {
        Unit::Won => tr!("억원"),
        Unit::Times => tr!("배"),
        Unit::Percent => "%",
    }
}

/// How much one of that unit is.
fn size(metric: Metric) -> f64 {
    match metric.unit() {
        Unit::Won if is_english() => BILLION as f64,
        Unit::Won => HUNDRED_MILLION as f64,
        Unit::Times => 1.0,
        Unit::Percent => 0.01,
    }
}

/// A limit as a number of that unit, to go on typing.
pub fn typed(metric: Metric, value: Option<f64>) -> String {
    let value = value.map(|value| plain(decimal(value / size(metric))));
    value.unwrap_or_default()
}

/// What somebody has typed. It may have another unit: `1.5조` is as good as `15,000`.
pub fn parse(metric: Metric, text: &str) -> Option<f64> {
    let is_space = |c: char| matches!(c, ',' | ' ' | '+' | '원' | '₩' | '배' | '%');
    let text: String = text.chars().filter(|c| !is_space(*c)).collect();
    let text = text.replace(super::MINUS, "-");
    let number = |text: &str| text.parse::<f64>().ok().filter(|v| v.is_finite());
    if metric.unit() != Unit::Won {
        let text = text.strip_suffix(['x', 'X']).unwrap_or(&text);
        return Some(number(text)? * size(metric));
    }
    if is_english() {
        let units = [('T', TRILLION), ('B', BILLION), ('M', 1_000_000)];
        let text = text.to_ascii_uppercase();
        let found = units
            .into_iter()
            .find_map(|(name, unit)| Some(number(text.strip_suffix(name)?)? * unit as f64));
        return found.or_else(|| Some(number(&text)? * size(metric)));
    }
    // `1조2300억`, where each part may be missing.
    let (trillions, rest) = match text.split_once('조') {
        Some((trillions, rest)) => (number(trillions)?, rest),
        None => (0.0, text.as_str()),
    };
    let rest = rest.strip_suffix('억').unwrap_or(rest);
    let hundreds = match rest {
        "" if text.contains('조') => 0.0,
        rest => number(rest)?,
    };
    Some(trillions * TRILLION as f64 + hundreds * HUNDRED_MILLION as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_company_is_worth_has_two_units_at_most() {
        let of = |v: f64| value(Metric::MarketCap, Some(v));
        assert_eq!(of(1.2345e12), "1조 2,300억");
        assert_eq!(of(12.04e12), "12조 400억");
        assert_eq!(of(3e12), "3조");
        assert_eq!(of(1.9996e12), "2조");
        assert_eq!(of(523.4e12), "523조");
        assert_eq!(of(4_893.7e12), "4,894조");
        assert_eq!(of(3.2514e11), "3,251억");
        assert_eq!(of(9.9996e11), "1조");
        assert_eq!(of(4.2e9), "42억");
        assert_eq!(of(1e300), "100,000,000,000경");
        assert_eq!(value(Metric::MarketCap, None), UNKNOWN);
    }

    #[test]
    fn figures_have_the_unit_that_people_know() {
        assert_eq!(value(Metric::Per, Some(12.345)), "12.35배");
        assert_eq!(value(Metric::Roe, Some(-0.1234)), "−12.3%");
        assert_eq!(value(Metric::RevenueGrowth, Some(0.2)), "+20.0%");
        assert_eq!(value(Metric::IncomeGrowth, Some(-0.2)), "−20.0%");
    }

    #[test]
    fn a_limit_says_exactly_what_it_is() {
        assert_eq!(range(Metric::Per, Range::up_to(12.0)), "12배 이하");
        assert_eq!(range(Metric::Per, Range::up_to(12.5)), "12.5배 이하");
        assert_eq!(range(Metric::Roe, Range::from(0.15)), "15% 이상");
        assert_eq!(range(Metric::Roe, Range::from(-0.075)), "−7.5% 이상");
        assert_eq!(range(Metric::MarketCap, Range::from(1e12)), "1조원 이상");
        let exact = Range::from(1.2345e12);
        assert_eq!(range(Metric::MarketCap, exact), "1조 2,345억원 이상");
        let between = Range {
            least: Some(0.03),
            most: Some(0.1),
        };
        assert_eq!(range(Metric::DividendYield, between), "3%–10%");
        assert_eq!(range(Metric::Roe, Range::default()), "제한 없음");
    }

    #[test]
    fn english_limits_are_in_billions() {
        vs_core::speak_here(vs_core::Language::English);
        let worth = Metric::MarketCap;
        assert_eq!(value(worth, Some(1.2345e12)), "₩1.23T");
        assert_eq!(range(worth, Range::from(1.2345e12)), "≥ ₩1.2345T");
        assert_eq!(range(Metric::Per, Range::up_to(12.5)), "≤ 12.5x");
        for (text, wanted) in [("500", 5e11), ("₩1.5t", 1.5e12), ("300M", 3e8)] {
            assert_eq!(parse(worth, text), Some(wanted), "{text}");
        }
        assert_eq!(parse(Metric::Per, "15x"), Some(15.0));
        for metric in Metric::ALL {
            for stop in metric.stops() {
                let read = parse(metric, &typed(metric, Some(*stop))).unwrap();
                assert!((read - stop).abs() <= stop.abs() * 1e-9, "{metric:?}");
            }
        }
    }

    #[test]
    fn a_limit_may_be_larger_than_anything() {
        let nines = "9".repeat(29);
        for metric in Metric::ALL {
            for text in [&nines, "1e30", "-1e30", "1e308"] {
                let limit = parse(metric, text);
                let range = Range {
                    least: limit,
                    most: limit,
                };
                assert!(
                    self::range(metric, range).contains('–'),
                    "{metric:?} {text}"
                );
                assert!(!typed(metric, limit).is_empty(), "{metric:?} {text}");
                assert_ne!(value(metric, limit), UNKNOWN, "{metric:?} {text}");
            }
        }
    }

    #[test]
    fn a_limit_is_typed_with_or_without_a_unit() {
        use Metric::*;
        let close = |metric, text: &str, wanted: f64| {
            let read = parse(metric, text).unwrap();
            assert!((read / wanted - 1.0).abs() < 1e-9, "{text}: {read}");
        };
        close(Per, "12.5", 12.5);
        close(Per, " 15배 ", 15.0);
        close(Roe, "12.5%", 0.125);
        close(Roe, "-5", -0.05);
        close(Roe, "−5", -0.05);
        close(MarketCap, "3,000", 3e11);
        close(MarketCap, "3000억", 3e11);
        close(MarketCap, "1.5조", 1.5e12);
        close(MarketCap, "1조 2,300억원", 1.23e12);
        for (metric, text) in [(Per, ""), (Per, "많이"), (Per, "1.2.3"), (MarketCap, "조")] {
            assert_eq!(parse(metric, text), None, "{text}");
        }
        // What is shown can be typed again.
        for metric in Metric::ALL {
            for stop in metric.stops() {
                let text = typed(metric, Some(*stop));
                let read = parse(metric, &text).unwrap();
                assert!(
                    (read - stop).abs() <= stop.abs() * 1e-9,
                    "{metric:?} {text}"
                );
            }
        }
    }
}
